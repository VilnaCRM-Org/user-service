//! Sign-in with e-mail and password (`SignInCommandHandler`, `UserCredentialValidator` and
//! `IssuedSessionFactory` of the PHP service).
//!
//! The handler checks the lockout, verifies the password in constant time whether or not the
//! account exists, and then either opens a session with its first refresh token or, for an account
//! with two-factor authentication, stores a pending step that waits for the second factor. It hands
//! the tokens back, which a command may not do; for that reason it is a use case that the REST and
//! the GraphQL adapter call, not a command on the bus.

pub mod credentials;
pub mod session;

use std::sync::Arc;
use std::time::Duration;

use crate::audit;
use shared_domain::{
    AuditEvent, AuditKind, AuditLog, AuditSubject, Metrics, NormalizedEmail, Uuid,
};
use user_domain::credential::HashingFailed;
use user_domain::lockout::LockoutStoreError;
use user_domain::session::{ClientContext, SessionStoreError};
use user_domain::user::{User, UserRepositoryError};

use credentials::Credentials;
use session::{IssuedTokens, SessionIssuer};

pub use credentials::{CredentialPorts, DUMMY_PASSWORD, Delay, TokioDelay};
pub use session::{SessionPorts, SessionSettings};

/// What a client asks for when it signs in.
#[derive(Clone, PartialEq, Eq)]
pub struct SignInRequest {
    /// The e-mail address as the client wrote it.
    pub email: String,
    /// The password; it is never logged.
    pub password: String,
    /// Whether the client asks to stay signed in.
    pub remember_me: bool,
    /// The address and the user agent of the client.
    pub client: ClientContext,
}

impl std::fmt::Debug for SignInRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignInRequest")
            .field("remember_me", &self.remember_me)
            .field("client", &self.client)
            .finish_non_exhaustive()
    }
}

/// How a sign-in ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignedIn {
    /// A session was opened: the client holds its tokens.
    Tokens(IssuedTokens),
    /// The account has two-factor authentication: the client holds the id of the pending step.
    TwoFactorPending {
        /// The identifier of the pending step.
        pending_session_id: String,
    },
}

/// Why a sign-in failed.
#[derive(Debug, thiserror::Error)]
pub enum SignInError {
    /// The e-mail address or the password is wrong.
    #[error("Invalid credentials.")]
    InvalidCredentials,
    /// The account is locked after too many failures.
    #[error("Account temporarily locked")]
    Locked {
        /// How long the client should wait.
        retry_after: Duration,
    },
    /// The lockout store cannot answer, or too many password hashes are waiting, so the sign-in
    /// is refused.
    #[error("the sign-in cannot be decided while the lockout store or the hasher is unavailable")]
    Unavailable {
        /// How long the client should wait.
        retry_after: Duration,
    },
    /// A store, the hasher or the signer failed.
    #[error("the sign-in failed")]
    Failed(#[source] SignInFailure),
}

/// What failed behind a [`SignInError::Failed`].
#[derive(Debug, thiserror::Error)]
pub enum SignInFailure {
    /// The user store failed.
    #[error("the user store failed")]
    Users(#[source] UserRepositoryError),
    /// The session store failed.
    #[error("the session store failed")]
    Sessions(#[source] SessionStoreError),
    /// The password of the account changed after it was verified, so no session or step was stored.
    #[error("the credentials changed while the sign-in ran")]
    CredentialsChanged,
    /// A password could not be hashed or checked.
    #[error("the password hasher failed")]
    Hashing(#[source] HashingFailed),
    /// The access token could not be signed.
    #[error("the access token could not be signed")]
    Signing(#[source] user_domain::access_token::IssueFailed),
}

impl From<UserRepositoryError> for SignInError {
    fn from(error: UserRepositoryError) -> Self {
        Self::Failed(SignInFailure::Users(error))
    }
}

impl From<SessionStoreError> for SignInError {
    fn from(error: SessionStoreError) -> Self {
        Self::Failed(SignInFailure::Sessions(error))
    }
}

/// How long a client is asked to wait when the queue of password hashes is full.
pub(crate) const HASHER_BUSY_RETRY_AFTER: Duration = Duration::from_secs(1);

impl From<HashingFailed> for SignInError {
    fn from(error: HashingFailed) -> Self {
        if error.is_busy() {
            Self::Unavailable {
                retry_after: HASHER_BUSY_RETRY_AFTER,
            }
        } else {
            Self::Failed(SignInFailure::Hashing(error))
        }
    }
}

impl From<LockoutStoreError> for SignInError {
    fn from(error: LockoutStoreError) -> Self {
        Self::Unavailable {
            retry_after: error.retry_after,
        }
    }
}

/// Signs users in.
#[derive(Debug, Clone)]
pub struct SignInHandler {
    credentials: Credentials,
    sessions: SessionIssuer,
    audit: Arc<dyn AuditLog>,
}

impl SignInHandler {
    /// The handler over the ports of the credential check and of the session issue, writing its
    /// events to `audit`.
    #[must_use]
    pub fn new(
        credentials: CredentialPorts,
        sessions: SessionPorts,
        settings: SessionSettings,
        audit: Arc<dyn AuditLog>,
    ) -> Self {
        Self {
            credentials: Credentials::new(credentials, Arc::clone(&audit)),
            sessions: SessionIssuer::new(sessions, settings),
            audit,
        }
    }

    /// The same handler, counting the accounts it locks in `metrics`
    /// (`user_service_account_lockouts_total`).
    #[must_use]
    pub fn with_metrics(mut self, metrics: Arc<dyn Metrics>) -> Self {
        self.credentials = self.credentials.with_metrics(metrics);
        self
    }

    /// Signs in the owner of the credentials.
    ///
    /// # Errors
    ///
    /// [`SignInError::Locked`] while the account is locked, [`SignInError::InvalidCredentials`]
    /// for a wrong address or password, [`SignInError::Unavailable`] when the lockout store is
    /// down and [`SignInError::Failed`] when another dependency fails. No session is created for
    /// any of them.
    pub async fn sign_in(&self, request: &SignInRequest) -> Result<SignedIn, SignInError> {
        let user = self.credentials.authenticate(request).await?;
        if user.is_two_factor_enabled() {
            let pending_session_id = self.sessions.begin_two_factor(&user, request).await?;
            return Ok(SignedIn::TwoFactorPending { pending_session_id });
        }
        let (session_id, tokens) = self.sessions.open(&user, request).await?;
        self.audit_signed_in(&user, session_id, request);
        Ok(SignedIn::Tokens(tokens))
    }

    fn audit_signed_in(&self, user: &User, session_id: Uuid, request: &SignInRequest) {
        self.audit.record(&with_client(
            AuditEvent::new(AuditKind::SigninSuccess, AuditSubject::User(user.id()))
                .with_session(session_id),
            request,
        ));
    }
}

/// The event with the address of the client, when it is one.
pub(crate) fn with_client(event: AuditEvent, request: &SignInRequest) -> AuditEvent {
    audit::from_address(event, &request.client.ip_address)
}

/// Who an event about `email` is about when the account does not exist.
pub(crate) fn unknown_subject(email: &str) -> AuditSubject {
    NormalizedEmail::parse(email).map_or(AuditSubject::Anonymous, AuditSubject::UnknownAccount)
}

#[cfg(test)]
pub(crate) mod doubles;
#[cfg(test)]
mod tests;
