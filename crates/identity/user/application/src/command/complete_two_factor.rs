//! Completes a sign-in with a second factor (`CompleteTwoFactorCommandHandler`).
//!
//! The client holds the identifier of a pending step that the sign-in stored. A valid TOTP code or
//! recovery code ends the step and opens the session as the sign-in does; a wrong code counts
//! against the step, which ends after five attempts (an attempt is reserved before the code is
//! checked). The tokens are the answer, which a command may not hand back, so this is a use case that the REST and the GraphQL adapter call.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::audit;
use shared_domain::{AuditEvent, AuditKind, AuditLog, AuditSubject, Clock};
use user_domain::session::{
    ClientContext, MAX_FAILED_ATTEMPTS, PendingTwoFactor, SessionStore, SessionStoreError,
};
use user_domain::two_factor::{TwoFactorStore, TwoFactorStoreError};
use user_domain::user::{User, UserRepository, UserRepositoryError};

use super::sign_in::session::{IssuedTokens, SessionIssuer};
use super::sign_in::{SessionPorts, SessionSettings, SignInFailure};
use super::two_factor::{Accepted, CodeChecker, Consumed, TwoFactorError};

/// At most this many recovery codes left earns a warning.
const WARNING_THRESHOLD: u64 = 2;

/// The reason of the audit event of a wrong code.
const REASON_INVALID_CODE: &str = "invalid_code";

/// The reason of the audit event of a code that was refused because the second factor is locked.
const REASON_LOCKED: &str = "locked";

/// What a client sends to complete a sign-in.
#[derive(Clone, PartialEq, Eq)]
pub struct CompleteTwoFactorRequest {
    /// The identifier of the pending step that the sign-in answered with.
    pub pending_session_id: String,
    /// A TOTP code or a recovery code; it is never logged.
    pub two_factor_code: String,
    /// The address and the user agent of the client.
    pub client: ClientContext,
}

impl std::fmt::Debug for CompleteTwoFactorRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompleteTwoFactorRequest")
            .field("client", &self.client)
            .finish_non_exhaustive()
    }
}

/// A completed sign-in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completed {
    /// The tokens of the new session.
    pub tokens: IssuedTokens,
    /// Whether the first factor asked to stay signed in.
    pub remember_me: bool,
    /// How many recovery codes are left, when a recovery code was used and few are.
    pub recovery_codes_remaining: Option<u64>,
    /// The warning that goes with [`Self::recovery_codes_remaining`].
    pub warning: Option<String>,
}

/// Why a sign-in could not be completed. The messages are the PHP ones (`User::TWO_FACTOR_*`).
#[derive(Debug, thiserror::Error)]
pub enum CompleteTwoFactorError {
    /// The step is unknown, ended, used up or belongs to an account without two-factor
    /// authentication.
    #[error("Invalid or expired two-factor session.")]
    SessionExpired,
    /// The account changed while the sign-in ran; no session is opened.
    #[error("Invalid credentials.")]
    CredentialsChanged,
    /// The code does not match; the step stays for a retry.
    #[error("Invalid two-factor code.")]
    CodeInvalid,
    /// Too many wrong codes of the account across its pending steps: its second factor is locked
    /// until the lock ends (security finding SEC-32).
    #[error("Too many two-factor attempts. Try again later.")]
    Locked {
        /// How long the client should wait.
        retry_after: Duration,
    },
    /// The queue of the hasher is full: the code was not looked at and the step is untouched.
    #[error("The service is temporarily unavailable. Please try again later.")]
    Unavailable {
        /// How long the client should wait.
        retry_after: Duration,
    },
    /// A store, the hasher or the signer failed.
    #[error("the second factor could not be completed")]
    Failed(#[source] CompleteTwoFactorFailure),
}

impl CompleteTwoFactorError {
    /// The stable code of [`CompleteTwoFactorError::SessionExpired`].
    pub const SESSION_EXPIRED_CODE: &'static str = "TWO_FACTOR_SESSION_EXPIRED";
    /// The stable code of [`CompleteTwoFactorError::CodeInvalid`].
    pub const CODE_INVALID_CODE: &'static str = TwoFactorError::CODE_INVALID_CODE;
    /// The stable code of [`CompleteTwoFactorError::Locked`].
    pub const LOCKED_CODE: &'static str = TwoFactorError::TOO_MANY_ATTEMPTS_CODE;
}

/// What failed behind a [`CompleteTwoFactorError::Failed`].
#[derive(Debug, thiserror::Error)]
pub enum CompleteTwoFactorFailure {
    /// The user store failed.
    #[error("the user store failed")]
    Users(#[source] UserRepositoryError),
    /// The session store failed.
    #[error("the session store failed")]
    Sessions(#[source] SessionStoreError),
    /// The recovery-code store failed.
    #[error("the two-factor store failed")]
    Store(#[source] TwoFactorStoreError),
    /// The check of the code failed.
    #[error("the check of the code failed")]
    Code(#[source] TwoFactorError),
    /// The session could not be opened.
    #[error("the session could not be opened")]
    Issue(#[source] SignInFailure),
}

impl From<UserRepositoryError> for CompleteTwoFactorError {
    fn from(error: UserRepositoryError) -> Self {
        Self::Failed(CompleteTwoFactorFailure::Users(error))
    }
}

impl From<SessionStoreError> for CompleteTwoFactorError {
    fn from(error: SessionStoreError) -> Self {
        Self::Failed(CompleteTwoFactorFailure::Sessions(error))
    }
}

impl From<TwoFactorStoreError> for CompleteTwoFactorError {
    fn from(error: TwoFactorStoreError) -> Self {
        Self::Failed(CompleteTwoFactorFailure::Store(error))
    }
}

/// A change of the account that overtook the sign-in is its own refusal; the rest are failures.
fn not_issued(failure: SignInFailure) -> CompleteTwoFactorError {
    match failure {
        SignInFailure::CredentialsChanged => CompleteTwoFactorError::CredentialsChanged,
        other @ (SignInFailure::Users(..)
        | SignInFailure::Sessions(..)
        | SignInFailure::Hashing(..)
        | SignInFailure::Signing(..)) => {
            CompleteTwoFactorError::Failed(CompleteTwoFactorFailure::Issue(other))
        }
    }
}

/// What completing a sign-in reads and writes beside the session ports.
#[derive(Debug, Clone)]
pub struct CompletePorts {
    /// The users.
    pub users: Arc<dyn UserRepository>,
    /// Checks and spends the code.
    pub checker: CodeChecker,
    /// The recovery codes, for the count of those that are left.
    pub store: Arc<dyn TwoFactorStore>,
    /// The `auth_audit` channel.
    pub audit: Arc<dyn AuditLog>,
}

/// Completes sign-ins with a second factor.
#[derive(Debug, Clone)]
pub struct CompleteTwoFactorHandler {
    ports: CompletePorts,
    sessions: Arc<dyn SessionStore>,
    clock: Arc<dyn Clock>,
    issuer: SessionIssuer,
}

impl CompleteTwoFactorHandler {
    /// The handler over `ports`, which opens its sessions through `sessions` with `settings`.
    #[must_use]
    pub fn new(ports: CompletePorts, sessions: SessionPorts, settings: SessionSettings) -> Self {
        Self {
            ports,
            sessions: Arc::clone(&sessions.sessions),
            clock: Arc::clone(&sessions.clock),
            issuer: SessionIssuer::new(sessions, settings),
        }
    }

    /// Spends the code, ends the pending step and opens the session.
    ///
    /// # Errors
    ///
    /// [`CompleteTwoFactorError::SessionExpired`] for a step that is unknown, ended, used up,
    /// taken by a parallel request or of an account without two-factor authentication;
    /// [`CompleteTwoFactorError::CodeInvalid`] for a wrong, replayed or used code, which counts
    /// against the step; [`CompleteTwoFactorError::Failed`] when a dependency fails.
    pub async fn complete(
        &self,
        request: &CompleteTwoFactorRequest,
    ) -> Result<Completed, CompleteTwoFactorError> {
        let now = self.clock.now();
        let pending = self
            .sessions
            .find_pending_two_factor(&request.pending_session_id, now)
            .await?
            .ok_or(CompleteTwoFactorError::SessionExpired)?;
        let attempts = self.reserve_attempt(&pending, now).await?;
        let user = self
            .ports
            .users
            .find_by_id(&pending.user_id)
            .await?
            .filter(User::is_two_factor_enabled)
            .ok_or(CompleteTwoFactorError::SessionExpired)?;
        let accepted = self.checked(&pending, attempts, &user, request).await?;
        // Only the request that ends the pending step may spend the code: a parallel request that
        // lost the step must not burn a recovery code and get no session for it.
        if !self
            .sessions
            .consume_pending_two_factor(&pending.id, now)
            .await?
        {
            return Err(CompleteTwoFactorError::SessionExpired);
        }
        let consumed = match self.ports.checker.spend(accepted).await {
            Ok(consumed) => consumed,
            Err(TwoFactorError::CodeInvalid) => return Err(CompleteTwoFactorError::CodeInvalid),
            Err(other) => {
                return Err(CompleteTwoFactorError::Failed(
                    CompleteTwoFactorFailure::Code(other),
                ));
            }
        };
        self.finish(&user, &pending, consumed, request).await
    }

    /// Checks the code of the request; a wrong code and a locked second factor are answered with
    /// their events.
    async fn checked(
        &self,
        pending: &PendingTwoFactor,
        attempts: u32,
        user: &User,
        request: &CompleteTwoFactorRequest,
    ) -> Result<Accepted, CompleteTwoFactorError> {
        match self
            .ports
            .checker
            .verify(user, &request.two_factor_code)
            .await
        {
            Ok(accepted) => Ok(accepted),
            Err(TwoFactorError::CodeInvalid) => {
                Err(self.rejected(pending, attempts, user, request).await?)
            }
            Err(TwoFactorError::TooManyAttempts { retry_after }) => {
                Err(self.locked_out(user, request, retry_after))
            }
            Err(TwoFactorError::Unavailable { retry_after }) => {
                // The hasher was busy and no code was looked at: the attempt is not used up.
                self.release_attempt(&pending.id).await;
                Err(CompleteTwoFactorError::Unavailable { retry_after })
            }
            Err(other) => Err(CompleteTwoFactorError::Failed(
                CompleteTwoFactorFailure::Code(other),
            )),
        }
    }

    /// Gives a reserved attempt back. A failure is logged only: the answer stays the busy one.
    async fn release_attempt(&self, id: &str) {
        let released = self.sessions.release_pending_attempt(id).await;
        released.unwrap_or_else(log_release_failure);
    }

    /// Reserves an attempt before the code is looked at, in one atomic step: of parallel requests
    /// on one step at most `MAX_FAILED_ATTEMPTS` get one and verify a code. The count includes
    /// this attempt.
    async fn reserve_attempt(
        &self,
        pending: &PendingTwoFactor,
        now: SystemTime,
    ) -> Result<u32, CompleteTwoFactorError> {
        self.sessions
            .reserve_pending_attempt(&pending.id, now, MAX_FAILED_ATTEMPTS)
            .await?
            .ok_or(CompleteTwoFactorError::SessionExpired)
    }

    /// Ends the step when the reserved attempt was the last, writes the event and answers the
    /// error of the request; the wrong code is already counted by the reservation.
    async fn rejected(
        &self,
        pending: &PendingTwoFactor,
        attempts: u32,
        user: &User,
        request: &CompleteTwoFactorRequest,
    ) -> Result<CompleteTwoFactorError, CompleteTwoFactorError> {
        if attempts >= MAX_FAILED_ATTEMPTS {
            self.sessions.delete_pending_two_factor(&pending.id).await?;
        }
        self.ports.audit.record(&with_client(
            AuditEvent::new(AuditKind::TwoFactorFailure, AuditSubject::User(user.id()))
                .with_reason(REASON_INVALID_CODE),
            request,
        ));
        Ok(CompleteTwoFactorError::CodeInvalid)
    }

    /// Answers the lock of the second factor, with the event of a refused code: the code of a
    /// locked account is never looked at.
    fn locked_out(
        &self,
        user: &User,
        request: &CompleteTwoFactorRequest,
        retry_after: Duration,
    ) -> CompleteTwoFactorError {
        self.ports.audit.record(&with_client(
            AuditEvent::new(AuditKind::TwoFactorFailure, AuditSubject::User(user.id()))
                .with_reason(REASON_LOCKED),
            request,
        ));
        CompleteTwoFactorError::Locked { retry_after }
    }

    /// Opens the session of a step whose code was accepted and writes the events.
    async fn finish(
        &self,
        user: &User,
        pending: &PendingTwoFactor,
        consumed: Consumed,
        request: &CompleteTwoFactorRequest,
    ) -> Result<Completed, CompleteTwoFactorError> {
        let (session_id, tokens) = self
            .issuer
            .open_for(user, &request.client, pending.remember_me)
            .await
            .map_err(not_issued)?;
        let remaining = match consumed {
            Consumed::Totp => None,
            Consumed::RecoveryCode => Some(
                self.ports
                    .store
                    .count_unused_recovery_codes(&user.id().to_string())
                    .await?,
            ),
        };
        let subject = AuditSubject::User(user.id());
        if remaining.is_some() {
            self.ports.audit.record(&with_client(
                AuditEvent::new(AuditKind::RecoveryCodeUsed, subject.clone()),
                request,
            ));
        }
        self.ports.audit.record(&with_client(
            AuditEvent::new(AuditKind::TwoFactorSuccess, subject.clone())
                .with_session(session_id)
                .with_reason(method_name(consumed)),
            request,
        ));
        self.ports.audit.record(&with_client(
            AuditEvent::new(AuditKind::SigninSuccess, subject).with_session(session_id),
            request,
        ));
        let warning = remaining.and_then(warning_for);
        Ok(Completed {
            tokens,
            remember_me: pending.remember_me,
            recovery_codes_remaining: remaining.filter(|_| warning.is_some()),
            warning,
        })
    }
}

/// The name of the method in the audit reason.
const fn method_name(consumed: Consumed) -> &'static str {
    match consumed {
        Consumed::Totp => "totp",
        Consumed::RecoveryCode => "recovery_code",
    }
}

/// The warning for `remaining` recovery codes, when there are few.
fn warning_for(remaining: u64) -> Option<String> {
    match remaining {
        0 => Some("All recovery codes have been used. Regenerate immediately.".to_owned()),
        1..=WARNING_THRESHOLD => Some(format!(
            "Only {remaining} recovery code(s) remaining. Regenerate soon."
        )),
        _ => None,
    }
}

/// The event with the address of the client, when it is one.
fn with_client(event: AuditEvent, request: &CompleteTwoFactorRequest) -> AuditEvent {
    audit::from_address(event, &request.client.ip_address)
}

fn log_release_failure(error: SessionStoreError) {
    tracing::warn!(%error, "a second-factor attempt was not given back");
}

#[cfg(test)]
pub(crate) mod doubles;
#[cfg(test)]
mod tests;
