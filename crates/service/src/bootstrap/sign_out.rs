//! The wiring of the sign-outs: their handlers over the ports that the sign-in already holds.

use std::sync::Arc;

use user_application::command::sign_out::{SignOutHandler, SignOutPorts};
use user_application::command::sign_out_all::SignOutAllHandler;
use user_application::http::sign_out::SignOutState;
use user_application::http::sign_out_all::SignOutAllState;
use user_application::session_guard::SessionGuard;

use super::Adapters;
use crate::config::Config;
use crate::http::session_gate::SessionGate;

/// The ports of both sign-outs.
fn ports(adapters: &Adapters, config: &Config) -> SignOutPorts {
    SignOutPorts {
        sessions: Arc::clone(&adapters.sign_in.sign_out),
        clock: Arc::clone(&adapters.clock),
        ids: Arc::clone(&adapters.uuid_generator),
        audit: Arc::clone(&adapters.audit),
        events_topic: config.kafka.events_topic.clone(),
    }
}

/// The state of the sign-out of the current session.
#[must_use]
pub(super) fn state(adapters: &Adapters, config: &Config) -> SignOutState {
    SignOutState {
        handler: Arc::new(SignOutHandler::new(ports(adapters, config))),
        clock: Arc::clone(&adapters.clock),
    }
}

/// The state of the sign-out of every session.
#[must_use]
pub(super) fn state_all(adapters: &Adapters, config: &Config) -> SignOutAllState {
    SignOutAllState {
        handler: Arc::new(SignOutAllHandler::new(
            ports(adapters, config),
            SessionGuard::new(
                Arc::clone(&adapters.sign_in.sessions),
                Arc::clone(&adapters.clock),
            ),
        )),
        clock: Arc::clone(&adapters.clock),
    }
}

/// The session gate of the protected routes, over the session store of the sign-in.
#[must_use]
pub(super) fn gate(adapters: &Adapters) -> SessionGate {
    SessionGate::new(
        Arc::clone(&adapters.sign_in.sessions),
        super::cached_reads(adapters),
        super::oauth::service_tokens(adapters),
        Arc::clone(&adapters.clock),
    )
}

/// Both sign-out states and the session gate.
#[must_use]
pub(super) fn wiring(
    adapters: &Adapters,
    config: &Config,
) -> (SignOutState, SignOutAllState, SessionGate) {
    (
        state(adapters, config),
        state_all(adapters, config),
        gate(adapters),
    )
}
