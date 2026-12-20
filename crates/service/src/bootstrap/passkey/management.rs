//! The wiring of the list and the removal of the passkeys of signed-in users.

use std::sync::Arc;

use user_application::command::passkey_management::{
    PasskeyManagementHandler, PasskeyManagementPorts,
};
use user_application::http::passkey_management::PasskeyManagementState;
use user_infrastructure::persistence::{PgPasskeyCredentials, PgPasskeyEvents};

use crate::bootstrap::Adapters;
use crate::bootstrap::profile::step_up;
use crate::config::Config;

/// The state of the passkey management routes.
///
/// The stores work over the pool of the adapters.
pub(in crate::bootstrap) fn state(adapters: &Adapters, config: &Config) -> PasskeyManagementState {
    let pool = adapters.pool.clone();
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
    PasskeyManagementState {
        handler: Arc::new(handler),
    }
}
