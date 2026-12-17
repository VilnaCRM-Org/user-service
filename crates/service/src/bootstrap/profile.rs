//! The wiring of the update of a profile (story 8.1).

use std::sync::Arc;

use shared_infrastructure::bus::{InMemoryCommandBus, InMemoryQueryBus};
use user_application::command::update_user::{UpdateUser, UpdateUserHandler, UpdateUserPorts};
use user_application::query::email_taken_by_other::{EmailTakenByOther, EmailTakenByOtherHandler};
use user_application::step_up::{StepUp, StepUpPorts};
use user_domain::user::UserRepository;

use super::two_factor::code_services;
use super::{Adapters, BootstrapError};
use crate::config::Config;

/// The handler of the update, over the adapters: the step-up of an address change checks the
/// session of the caller and the second-factor code with the services of the two-factor handlers.
#[must_use]
fn update_user_handler(adapters: &Adapters, config: &Config) -> UpdateUserHandler {
    let (checker, _issuer) = code_services(adapters);
    UpdateUserHandler::new(UpdateUserPorts {
        users: Arc::clone(&adapters.users),
        hasher: Arc::clone(&adapters.hasher),
        step_up: StepUp::new(StepUpPorts {
            sessions: Arc::clone(&adapters.sign_in.sessions),
            checker,
            clock: Arc::clone(&adapters.clock),
        }),
        store: Arc::clone(&adapters.two_factor.profile),
        clock: Arc::clone(&adapters.clock),
        ids: Arc::clone(&adapters.uuid_generator),
        audit: Arc::clone(&adapters.audit),
        events_topic: config.kafka.events_topic.clone(),
    })
}

/// Registers the update of a profile (story 8.1).
///
/// # Errors
///
/// [`BootstrapError::DuplicateHandler`] when the command has two handlers.
pub(super) fn register_commands(
    bus: InMemoryCommandBus,
    adapters: &Adapters,
    config: &Config,
) -> Result<InMemoryCommandBus, BootstrapError> {
    Ok(bus.register::<UpdateUser, _>(update_user_handler(adapters, config))?)
}

/// Registers the query that tells whether another account has an address (story 8.1).
///
/// # Errors
///
/// [`BootstrapError::DuplicateHandler`] when the query has two handlers.
pub(super) fn register_queries(
    bus: InMemoryQueryBus,
    repository: &Arc<dyn UserRepository>,
) -> Result<InMemoryQueryBus, BootstrapError> {
    Ok(bus
        .register::<EmailTakenByOther, _>(EmailTakenByOtherHandler::new(Arc::clone(repository)))?)
}
