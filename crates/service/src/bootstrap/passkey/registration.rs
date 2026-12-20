//! The wiring of the passkey registration of signed-in users.

use std::sync::Arc;

use shared_infrastructure::persistence::connect_lazy;
use user_application::command::passkey_registration::{
    PasskeyRegistrationHandler, PasskeyRegistrationPorts,
};
use user_application::http::passkey_registration::PasskeyRegistrationState;
use user_infrastructure::persistence::{
    PgPasskeyChallenges, PgPasskeyCredentials, PgPasskeyEvents,
};
use user_infrastructure::webauthn::WebauthnPasskeys;

use super::configuration;
use crate::bootstrap::profile::step_up;
use crate::bootstrap::{Adapters, BootstrapError};
use crate::config::Config;

/// The state of the passkey registration routes.
///
/// The stores work over the pool of the adapters; without a pool they work over one that connects
/// on first use, so that the handler is built for a test that never reaches it.
///
/// # Errors
///
/// [`BootstrapError::Database`] when the database settings are unusable and
/// [`BootstrapError::Passkey`] when the relying party is misconfigured.
pub(in crate::bootstrap) fn state(
    adapters: &Adapters,
    config: &Config,
) -> Result<PasskeyRegistrationState, BootstrapError> {
    let pool = match &adapters.pool {
        Some(pool) => pool.clone(),
        None => connect_lazy(&config.database)?,
    };
    let verifier = WebauthnPasskeys::new(&configuration(config)?);
    let handler = PasskeyRegistrationHandler::new(PasskeyRegistrationPorts {
        users: Arc::clone(&adapters.users),
        challenges: Arc::new(PgPasskeyChallenges::new(pool.clone())),
        credentials: Arc::new(PgPasskeyCredentials::new(pool.clone())),
        events: Arc::new(PgPasskeyEvents::new(pool)),
        events_topic: config.kafka.events_topic.clone(),
        audit: Arc::clone(&adapters.audit),
        step_up: step_up(adapters),
        verifier: Arc::new(verifier),
        clock: Arc::clone(&adapters.clock),
        ids: Arc::clone(&adapters.uuid_generator),
    });
    Ok(PasskeyRegistrationState {
        handler: Arc::new(handler),
    })
}
