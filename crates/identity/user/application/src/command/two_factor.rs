//! What the four two-factor use cases share: the error, the check of a code and the recovery-code
//! batch.
//!
//! Story 7.3 (the completion of a sign-in with a second factor) takes its check of a code from
//! here too.

pub mod checker;
pub mod error;
pub mod issuer;
pub mod lockout;

use crate::session_guard::SessionGuard;
use serde_json::json;
use shared_application::outbox::{EnvelopeError, user_event_message};
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{AggregateRoot as _, DomainEvent};
use user_domain::access_token::{Principal, ROLE_USER};
use user_domain::user::{User, UserRepository};

pub use checker::{Accepted, CheckerPorts, CodeChecker, Consumed};
pub use error::{TwoFactorError, TwoFactorFailure};
pub use issuer::{IssuedCodes, RecoveryCodeIssuer};
pub use lockout::SecondFactorLockout;

/// [`resolve`], and then the session of `caller`, which has to be active (see
/// [`crate::session_guard`]).
pub(crate) async fn resolve_signed_in(
    users: &dyn UserRepository,
    session: &SessionGuard,
    caller: &Principal,
) -> Result<User, TwoFactorError> {
    let user = resolve(users, caller).await?;
    if session.holds(caller).await? {
        Ok(user)
    } else {
        Err(TwoFactorError::AuthenticationRequired)
    }
}

/// The account that the access token names, or [`TwoFactorError::AuthenticationRequired`] when
/// it is gone (`AuthenticatedUserResolver`).
///
/// # Errors
///
/// [`TwoFactorError::AccessDenied`] for a token without `ROLE_USER`,
/// [`TwoFactorError::AuthenticationRequired`] for an account that does not exist and
/// [`TwoFactorError::Failed`] when the user store fails.
pub(crate) async fn resolve(
    users: &dyn UserRepository,
    caller: &Principal,
) -> Result<User, TwoFactorError> {
    if !caller.has_role(ROLE_USER) {
        return Err(TwoFactorError::AccessDenied);
    }
    users
        .find_by_id(caller.subject())
        .await?
        .ok_or(TwoFactorError::AuthenticationRequired)
}

/// The envelopes of `events`: the id of the user and the event name, never the address.
///
/// # Errors
///
/// [`EnvelopeError`] when an event cannot be written.
pub(crate) fn messages_of(
    events: &[Box<dyn DomainEvent>],
    topic: &str,
) -> Result<Vec<OutboxMessage>, EnvelopeError> {
    events
        .iter()
        .map(|event| {
            let data = json!({ "userId": event.aggregate_id().to_string() });
            user_event_message(topic, event.as_ref(), &data)
        })
        .collect()
}

/// The envelopes of the events that `user` recorded.
///
/// # Errors
///
/// [`EnvelopeError`] when an event cannot be written.
pub(crate) fn outbox_of(user: &mut User, topic: &str) -> Result<Vec<OutboxMessage>, EnvelopeError> {
    messages_of(&user.pull_domain_events(), topic)
}

#[cfg(test)]
pub(crate) mod doubles;
#[cfg(test)]
mod tests;
