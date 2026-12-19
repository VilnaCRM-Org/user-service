//! The confirmation of a password reset: what a token must satisfy, the transaction that applies
//! the new password, and the hook that other contexts register to drop their credentials in that
//! transaction.
//!
//! A token is checked in the order of the PHP validators: it must exist, then not be expired, then
//! not be used. The confirmation itself is one transaction: the token is consumed with one
//! conditional write, the password of the user is replaced, the registered hooks run, every
//! session and refresh token of the user is revoked and the outbox rows and the mail intents are
//! written. Nothing is kept when a step fails. The transaction is opaque to the code that calls
//! the port: only the adapter that owns it, and the hooks written for that adapter, know its
//! concrete type and reach it through [`ResetTransaction::as_any_mut`].

use std::any::Any;
use std::sync::Arc;
use std::time::SystemTime;

use shared_domain::port::mail::MailIntent;
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{BoxError, Classified, ErrorClass};

use super::PasswordResetToken;
use crate::session::RevocationReason;
use crate::user::User;

/// Why a token cannot reset a password.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TokenRefusal {
    /// No token has the digest.
    #[error("Password reset token not found")]
    NotFound,
    /// The token expired.
    #[error("Password reset token has expired")]
    Expired,
    /// The token was used already.
    #[error("Password reset token has already been used")]
    AlreadyUsed,
}

/// The reason recorded on the sessions and the refresh tokens that a confirmation revokes.
pub const REVOCATION_REASON: RevocationReason = RevocationReason::PasswordReset;

/// Checks the token found for a digest, in the order of the PHP validators: existence, expiry,
/// use, and hands it back when it can be used. A token that is both expired and used is refused as
/// expired.
///
/// # Errors
///
/// The [`TokenRefusal`] that says why the token cannot be used at `now`.
pub fn check(
    token: Option<PasswordResetToken>,
    now: SystemTime,
) -> Result<PasswordResetToken, TokenRefusal> {
    let token = token.ok_or(TokenRefusal::NotFound)?;
    if token.is_expired(now) {
        return Err(TokenRefusal::Expired);
    }
    if token.is_used {
        return Err(TokenRefusal::AlreadyUsed);
    }
    Ok(token)
}

/// The transaction in which a reset is confirmed, as a hook sees it.
pub trait ResetTransaction: Send {
    /// The concrete transaction of the adapter, for a hook written for that adapter.
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

/// Drops the credentials that a context keeps for a user whose password was reset (the passkeys),
/// inside the transaction of the confirmation.
///
/// A failure rolls the whole confirmation back.
#[async_trait::async_trait]
pub trait CredentialResetHook: std::fmt::Debug + Send + Sync {
    /// Removes the credentials of `user` that this hook owns.
    ///
    /// # Errors
    ///
    /// Any error; the confirmation is rolled back.
    async fn reset(
        &self,
        transaction: &mut dyn ResetTransaction,
        user: &User,
    ) -> Result<(), BoxError>;
}

/// Builds the outbox message of the revocation of every session, given how many sessions the
/// confirmation revoked; the count is known only inside the transaction.
pub type RevocationMessage = Arc<dyn Fn(u64) -> Result<OutboxMessage, BoxError> + Send + Sync>;

/// Everything one confirmation writes in one transaction.
pub struct PasswordResetConfirmation {
    /// The digest of the token that is consumed.
    pub token_hash: String,
    /// The user with the new password hash already set.
    pub user: User,
    /// The time the token is checked and the revocations are recorded at.
    pub now: SystemTime,
    /// Builds the message of the revocation of every session.
    pub revocation: RevocationMessage,
    /// The envelopes of the other events of the confirmation, written after the revocation.
    pub outbox: Vec<OutboxMessage>,
    /// The mails to deliver.
    pub mails: Vec<MailIntent>,
}

impl std::fmt::Debug for PasswordResetConfirmation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasswordResetConfirmation")
            .field("user_id", &self.user.id())
            .finish_non_exhaustive()
    }
}

/// A confirmation was not applied.
#[derive(Debug, thiserror::Error)]
pub enum ConfirmationError {
    /// The token cannot be used; nothing was changed.
    #[error(transparent)]
    Refused(#[from] TokenRefusal),
    /// The account does not exist any more; nothing was changed.
    #[error("the account does not exist")]
    UserGone,
    /// The store could not answer.
    #[error("the password-reset store is unavailable")]
    Unavailable,
    /// A hook failed.
    #[error("a credential reset hook failed")]
    Hook(#[source] BoxError),
}

impl Classified for ConfirmationError {
    fn class(&self) -> ErrorClass {
        match self {
            Self::Refused(TokenRefusal::NotFound) | Self::UserGone => ErrorClass::NotFound,
            Self::Refused(TokenRefusal::Expired | TokenRefusal::AlreadyUsed) => {
                ErrorClass::Validation
            }
            Self::Unavailable | Self::Hook(_) => ErrorClass::Transient,
        }
    }
}

/// Confirms password resets.
#[async_trait::async_trait]
pub trait PasswordResetConfirmer: std::fmt::Debug + Send + Sync {
    /// The token with the digest `token_hash`, used and expired ones included.
    ///
    /// # Errors
    ///
    /// [`ConfirmationError::Unavailable`] when the store fails.
    async fn find(&self, token_hash: &str)
    -> Result<Option<PasswordResetToken>, ConfirmationError>;

    /// In one transaction: consumes the token, replaces the password of the user, runs every
    /// hook, revokes the sessions and refresh tokens of the user and writes the outbox rows and
    /// the mails. Answers how many sessions were revoked. The caches of the user are forgotten
    /// after the commit.
    ///
    /// # Errors
    ///
    /// [`ConfirmationError::Refused`] when the token cannot be consumed any more,
    /// [`ConfirmationError::UserGone`] when the account does not exist,
    /// [`ConfirmationError::Unavailable`] when the store fails,
    /// [`ConfirmationError::Hook`] when a hook fails.
    async fn confirm(
        &self,
        confirmation: &PasswordResetConfirmation,
        hooks: &[Arc<dyn CredentialResetHook>],
    ) -> Result<u64, ConfirmationError>;
}

#[cfg(test)]
mod tests;
