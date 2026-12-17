//! The wiring of the token refresh: its handler over the ports that the sign-in already holds.

use std::sync::Arc;

use user_application::command::refresh_token::{RefreshSettings, RefreshTokenHandler};
use user_application::command::sign_in::SessionPorts;
use user_application::http::refresh_token::RefreshTokenState;

use super::Adapters;
use crate::config::Config;

/// The state of the refresh route: the handler of the lifetimes of the configuration.
#[must_use]
pub(super) fn state(adapters: &Adapters, config: &Config) -> RefreshTokenState {
    let ports = &adapters.sign_in;
    let handler = RefreshTokenHandler::new(
        Arc::clone(&adapters.users),
        SessionPorts {
            sessions: Arc::clone(&ports.sessions),
            access_tokens: Arc::clone(&adapters.access_tokens),
            tokens: Arc::clone(&ports.tokens),
            hashes: Arc::clone(&ports.token_hashes),
            clock: Arc::clone(&adapters.clock),
            ids: Arc::clone(&adapters.uuid_generator),
        },
        RefreshSettings {
            refresh_token_lifetime: config.tokens.refresh_token_ttl,
            grace_window: config.tokens.refresh_token_grace_window,
        },
        Arc::clone(&adapters.audit),
    );
    RefreshTokenState {
        handler: Arc::new(handler),
    }
}
