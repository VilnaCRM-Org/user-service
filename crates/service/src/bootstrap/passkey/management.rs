//! The wiring of the list and the removal of the passkeys of signed-in users.

use std::sync::Arc;

use shared_infrastructure::persistence::connect_lazy;
use user_application::command::passkey_management::{
    PasskeyManagementHandler, PasskeyManagementPorts,
};
use user_application::http::passkey_management::PasskeyManagementState;
use user_infrastructure::persistence::{PgPasskeyCredentials, PgPasskeyEvents};

use crate::bootstrap::profile::step_up;
use crate::bootstrap::{Adapters, BootstrapError};
use crate::config::Config;

/// The state of the passkey management routes.
///
/// The stores work over the pool of the adapters; without a pool they work over one that connects
/// on first use, so that the handler is built for a test that never reaches it.
///
/// # Errors
///
/// [`BootstrapError::Database`] when the database settings are unusable.
pub(in crate::bootstrap) fn state(
    adapters: &Adapters,
    config: &Config,
) -> Result<PasskeyManagementState, BootstrapError> {
    let pool = match &adapters.pool {
        Some(pool) => pool.clone(),
        None => connect_lazy(&config.database)?,
    };
    let handler = PasskeyManagementHandler::new(PasskeyManagementPorts {
        users: Arc::clone(&adapters.users),
        credentials: Arc::new(PgPasskeyCredentials::new(pool.clone())),
        identities: Arc::clone(&adapters.social.identities),
        step_up: step_up(adapters),
        events: Arc::new(PgPasskeyEvents::new(pool)),
        events_topic: config.kafka.events_topic.clone(),
        audit: Arc::clone(&adapters.audit),
        clock: Arc::clone(&adapters.clock),
        ids: Arc::clone(&adapters.uuid_generator),
    });
    Ok(PasskeyManagementState {
        handler: Arc::new(handler),
    })
}
