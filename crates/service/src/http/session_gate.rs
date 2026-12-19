//! The session behind an access token (PHP `AccessTokenUserResolver::validateSession`).
//!
//! A signed token stays valid for its lifetime, but a user token is only accepted while its
//! session exists and is neither revoked nor expired: this is what makes a sign-out end the access
//! of a token that has not expired yet. A service token has no session and is let through.
//! A user token also needs its account: PHP `AccessTokenUserResolver` loads the user of the subject
//! on every request and refuses a token whose user is gone with the 401 "Authentication required.".
//! Without the session or the account the answer is the 401 of any wrong token; when a store cannot
//! answer the request is refused with a 503, never let through.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use shared_application::http::Problem;
use shared_domain::Clock;
use user_application::problem::sign_in::TEMPORARILY_UNAVAILABLE;
use user_domain::access_token::{Principal, ROLE_SERVICE};
use user_domain::session::SessionStore;
use user_domain::user::UserRepository;

use super::auth::unauthorized;
use crate::oauth_resource_owner::looks_like_uuid;

/// Looks the session of a token up.
#[derive(Debug, Clone)]
pub struct SessionGate {
    sessions: Arc<dyn SessionStore>,
    users: Arc<dyn UserRepository>,
    clock: Arc<dyn Clock>,
}

impl SessionGate {
    /// The gate over `sessions` and `users`, which judges expiry by `clock`.
    #[must_use]
    pub fn new(
        sessions: Arc<dyn SessionStore>,
        users: Arc<dyn UserRepository>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            sessions,
            users,
            clock,
        }
    }

    /// What the session of `principal` allows.
    async fn admit(&self, principal: &Principal) -> Admission {
        if principal.has_role(ROLE_SERVICE) {
            return Admission::Allowed;
        }
        let Some(session_id) = principal.session_id() else {
            return Admission::Refused;
        };
        let now = self.clock.now();
        match self.sessions.find_session(session_id, now).await {
            Ok(Some(session)) if session.is_active(now) => self.account(principal).await,
            Ok(_) => Admission::Refused,
            Err(_unavailable) => Admission::Unavailable,
        }
    }

    /// Whether the account of the subject still exists: a UUID names the id, any other subject the
    /// address.
    async fn account(&self, principal: &Principal) -> Admission {
        let subject = principal.subject();
        let found = if looks_like_uuid(subject) {
            self.users.find_by_id(subject).await
        } else {
            self.users.find_by_email(subject).await
        };
        match found {
            Ok(Some(_user)) => Admission::Allowed,
            Ok(None) => Admission::Refused,
            Err(_unavailable) => Admission::Unavailable,
        }
    }
}

enum Admission {
    Allowed,
    Refused,
    Unavailable,
}

/// Refuses a request whose user token names no active session. It runs after
/// [`authenticate`](super::auth::authenticate), which puts the principal in the request.
pub async fn require_active_session(
    State(gate): State<SessionGate>,
    request: Request,
    next: Next,
) -> Response {
    let admission = match request.extensions().get::<Principal>() {
        Some(principal) => gate.admit(principal).await,
        None => Admission::Allowed,
    };
    match admission {
        Admission::Allowed => next.run(request).await,
        Admission::Refused => unauthorized(),
        Admission::Unavailable => Problem::new(StatusCode::SERVICE_UNAVAILABLE)
            .with_detail(TEMPORARILY_UNAVAILABLE)
            .into_response(),
    }
}

#[cfg(test)]
mod tests;
