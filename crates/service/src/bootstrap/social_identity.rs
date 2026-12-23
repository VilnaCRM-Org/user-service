//! The wiring of the linking and of the unlinking of social identities (story 11.3): the handler
//! that starts and completes a link, the command that unlinks, and the reads of the linked
//! providers.

use std::sync::Arc;

use shared_infrastructure::bus::{InMemoryCommandBus, InMemoryQueryBus};
use user_application::command::social_link::events::SocialEvents;
use user_application::command::social_link::{SocialLinkHandler, SocialLinkPorts};
use user_application::command::social_unlink::{
    SocialUnlinkHandler, SocialUnlinkPorts, UnlinkSocialIdentity,
};
use user_application::query::social_identities::{
    GetSocialIdentity, ListSocialIdentities, SocialIdentitiesHandler,
};
use user_domain::social::SocialFlows;

use super::profile::step_up;
use super::{Adapters, BootstrapError};
use crate::config::Config;

/// The publisher of the events of a link and of an unlink.
fn events(adapters: &Adapters, config: &Config) -> SocialEvents {
    SocialEvents::new(
        Arc::clone(&adapters.social.events),
        config.kafka.events_topic.clone(),
        Arc::clone(&adapters.clock),
        Arc::clone(&adapters.uuid_generator),
    )
}

/// The handler that starts a link and completes it in the callback, over the flows of the sign-in.
pub(super) fn link_handler(
    adapters: &Adapters,
    config: &Config,
    flows: &Arc<dyn SocialFlows>,
) -> SocialLinkHandler {
    SocialLinkHandler::new(SocialLinkPorts {
        audit: Arc::clone(&adapters.audit),
        flows: Arc::clone(flows),
        providers: adapters.social.providers.clone(),
        identities: Arc::clone(&adapters.social.identities),
        unlinks: Arc::clone(&adapters.social.unlinks),
        users: Arc::clone(&adapters.users),
        sessions: Arc::clone(&adapters.sign_in.sessions),
        step_up: step_up(adapters),
        events: events(adapters, config),
        clock: Arc::clone(&adapters.clock),
        ids: Arc::clone(&adapters.uuid_generator),
    })
}

/// Registers the unlink of a provider.
///
/// # Errors
///
/// [`BootstrapError::DuplicateHandler`] when the command has two handlers.
pub(super) fn register_commands(
    bus: InMemoryCommandBus,
    adapters: &Adapters,
    config: &Config,
) -> Result<InMemoryCommandBus, BootstrapError> {
    let handler = SocialUnlinkHandler::new(SocialUnlinkPorts {
        audit: Arc::clone(&adapters.audit),
        users: Arc::clone(&adapters.users),
        identities: Arc::clone(&adapters.social.identities),
        passkeys: super::passkey::credentials(adapters),
        step_up: step_up(adapters),
        events: events(adapters, config),
        clock: Arc::clone(&adapters.clock),
        ids: Arc::clone(&adapters.uuid_generator),
    });
    Ok(bus.register::<UnlinkSocialIdentity, _>(handler)?)
}

/// Registers the reads of the linked providers.
///
/// # Errors
///
/// [`BootstrapError::DuplicateHandler`] when a query has two handlers.
pub(super) fn register_queries(
    bus: InMemoryQueryBus,
    adapters: &Adapters,
) -> Result<InMemoryQueryBus, BootstrapError> {
    let handler = SocialIdentitiesHandler::new(Arc::clone(&adapters.social.identities));
    Ok(bus
        .register::<ListSocialIdentities, _>(handler.clone())?
        .register::<GetSocialIdentity, _>(handler)?)
}
