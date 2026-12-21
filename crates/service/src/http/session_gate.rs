//! The session behind an access token (PHP `AccessTokenUserResolver::validateSession`).
//!
//! A signed token stays valid for its lifetime, but a user token is only accepted while its
//! session exists and is neither revoked nor expired: this is what makes a sign-out end the access
//! of a token that has not expired yet. A service token has no session: it is let through only
//! while its stored record is neither revoked nor expired and its client is active.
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
use user_application::query::get_user::RequestUser;
use user_domain::access_token::{Principal, ROLE_SERVICE};
use user_domain::session::SessionStore;
use user_domain::user::UserRepository;

use super::auth::unauthorized;
use crate::oauth_resource_owner::looks_like_uuid;
use crate::service_tokens::ServiceTokens;

/// Looks the session of a token up.
#[derive(Debug, Clone)]
pub struct SessionGate {
    sessions: Arc<dyn SessionStore>,
    users: Arc<dyn UserRepository>,
    service_tokens: Arc<dyn ServiceTokens>,
    clock: Arc<dyn Clock>,
}

impl SessionGate {
    /// The gate over `sessions`, `users` and `service_tokens`, which judges expiry by `clock`.
    #[must_use]
    pub fn new(
        sessions: Arc<dyn SessionStore>,
        users: Arc<dyn UserRepository>,
        service_tokens: Arc<dyn ServiceTokens>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            sessions,
            users,
            service_tokens,
            clock,
        }
    }

    /// What the session of `principal` allows.
    async fn admit(&self, principal: &Principal) -> Admission {
        if principal.has_role(ROLE_SERVICE) {
            return self.service(principal).await;
        }
        let Some(session_id) = principal.session_id() else {
            return Admission::Refused;
        };
        let now = self.clock.now();
        match self.sessions.find_session(session_id, now).await {
            Ok(Some(session)) if session.is_active(now) => {
                self.account(principal, &session.user_id).await
            }
            Ok(_) => Admission::Refused,
            Err(_unavailable) => Admission::Unavailable,
        }
    }

    /// Whether the record of a service token is usable: the token id is its `sid`, the subject
    /// the client.
    async fn service(&self, principal: &Principal) -> Admission {
        let token_id = principal.session_id().unwrap_or_default();
        match self
            .service_tokens
            .is_usable(token_id, principal.subject())
            .await
        {
            Ok(true) => Admission::Allowed(None),
            Ok(false) => Admission::Refused,
            Err(_unavailable) => Admission::Unavailable,
        }
    }

    /// Whether the account of the subject still exists and owns the session: a UUID names the
    /// id, any other subject the address.
    async fn account(&self, principal: &Principal, session_owner: &str) -> Admission {
        let subject = principal.subject();
        let by_id = looks_like_uuid(subject);
        let found = if by_id {
            self.users.find_by_id(subject).await
        } else {
            self.users.find_by_email(subject).await
        };
        match found {
            Ok(Some(user)) if user.id().to_string() == session_owner => {
                // Only an account read by identifier is what the handlers read again for the subject.
                Admission::Allowed(by_id.then(|| RequestUser::new(subject, user)))
            }
            Ok(Some(_other_owner)) => Admission::Refused,
            Ok(None) => Admission::Refused,
            Err(_unavailable) => Admission::Unavailable,
        }
    }
}

enum Admission {
    /// Let through, with the account the gate loaded when handlers may reuse it.
    Allowed(Option<RequestUser>),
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
        None => Admission::Allowed(None),
    };
    match admission {
        Admission::Allowed(Some(loaded)) => loaded.scope(next.run(request)).await,
        Admission::Allowed(None) => next.run(request).await,
        Admission::Refused => unauthorized(),
        Admission::Unavailable => Problem::new(StatusCode::SERVICE_UNAVAILABLE)
            .with_detail(TEMPORARILY_UNAVAILABLE)
            .into_response(),
    }
}

#[cfg(test)]
mod tests;
