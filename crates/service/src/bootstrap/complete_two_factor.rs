//! The wiring of the completion of a sign-in with a second factor: its handler over the ports that
//! the sign-in and the two-factor use cases already hold.

use std::sync::Arc;

use user_application::command::complete_two_factor::{CompletePorts, CompleteTwoFactorHandler};
use user_application::command::sign_in::{SessionPorts, SessionSettings};
use user_application::http::complete_two_factor::CompleteTwoFactorState;
use user_application::http::sign_in::cookie::AuthCookie;

use super::{Adapters, two_factor};
use crate::config::Config;

/// The state of the route: the handler of the lifetimes of the configuration, and the cookie.
#[must_use]
pub(super) fn state(adapters: &Adapters, config: &Config) -> CompleteTwoFactorState {
    let ports = &adapters.sign_in;
    let (checker, _issuer) = two_factor::code_services(adapters);
    let handler = CompleteTwoFactorHandler::new(
        CompletePorts {
            users: Arc::clone(&adapters.users),
            checker,
            store: Arc::clone(&adapters.two_factor.store),
            audit: Arc::clone(&adapters.audit),
        },
        SessionPorts {
            sessions: Arc::clone(&ports.sessions),
            access_tokens: Arc::clone(&adapters.access_tokens),
            tokens: Arc::clone(&ports.tokens),
            hashes: Arc::clone(&ports.token_hashes),
            clock: Arc::clone(&adapters.clock),
            ids: Arc::clone(&adapters.uuid_generator),
        },
        SessionSettings {
            standard_session_ttl: config.auth.standard_session_ttl,
            remember_me_session_ttl: config.auth.remember_me_session_ttl,
            refresh_token_lifetime: config.tokens.refresh_token_ttl,
            pending_two_factor_ttl: config.tokens.pending_two_factor_ttl,
        },
    );
    CompleteTwoFactorState {
        handler: Arc::new(handler),
        cookie: AuthCookie {
            standard_max_age: config.auth.standard_cookie_max_age,
            remember_me_max_age: config.auth.remember_me_cookie_max_age,
        },
        clock: Arc::clone(&adapters.clock),
    }
}
