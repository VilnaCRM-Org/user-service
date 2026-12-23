//! The session of a successful sign-in (`IssuedSessionFactory`, `ExpiringPendingTwoFactorFactory`).

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use shared_domain::{Clock, Uuid, UuidGenerator};
use user_domain::access_token::{AccessTokenIssuer, IssueFailed};
use user_domain::credential::{TokenGenerator, TokenHash};
use user_domain::session::{ClientContext, PendingTwoFactor, RefreshToken, Session, SessionStore};
use user_domain::user::User;

use super::{SignInError, SignInFailure, SignInRequest};

/// The number of random bytes of the secret of a refresh token.
const REFRESH_SECRET_BYTES: usize = 32;

/// How long sessions and steps live.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionSettings {
    /// How long a session without remember-me lasts.
    pub standard_session_ttl: Duration,
    /// How long a remember-me session lasts.
    pub remember_me_session_ttl: Duration,
    /// How long a refresh token lasts.
    pub refresh_token_lifetime: Duration,
    /// How long a sign-in waits for its second factor.
    pub pending_two_factor_ttl: Duration,
}

/// What opening a session reads and writes.
#[derive(Debug, Clone)]
pub struct SessionPorts {
    /// The sessions, refresh tokens and pending steps.
    pub sessions: Arc<dyn SessionStore>,
    /// Signs the access tokens.
    pub access_tokens: Arc<dyn AccessTokenIssuer>,
    /// Creates the secret of a refresh token.
    pub tokens: Arc<dyn TokenGenerator>,
    /// Hashes the secret of a refresh token for storage.
    pub hashes: Arc<dyn TokenHash>,
    /// The time.
    pub clock: Arc<dyn Clock>,
    /// The identifiers.
    pub ids: Arc<dyn UuidGenerator>,
}

/// The tokens a client holds after it signed in.
#[derive(Clone, PartialEq, Eq)]
pub struct IssuedTokens {
    /// The access token (a JWT).
    pub access_token: String,
    /// The refresh token: the secret, of which only the hash is stored.
    pub refresh_token: String,
}

impl std::fmt::Debug for IssuedTokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IssuedTokens").finish_non_exhaustive()
    }
}

/// A session that is built and signed but not stored yet, for a use case that stores it together
/// with other rows in one transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedSession {
    /// The identifier of the session.
    pub session_id: Uuid,
    /// The session.
    pub session: Session,
    /// Its first refresh token, as stored: the digest of the secret.
    pub refresh_token: RefreshToken,
    /// What the client holds.
    pub tokens: IssuedTokens,
}

/// Opens sessions and pending second-factor steps.
///
/// The completion of the second factor (story 7.3) opens its session through
/// [`SessionIssuer::open_for`].
#[derive(Debug, Clone)]
pub struct SessionIssuer {
    ports: SessionPorts,
    settings: SessionSettings,
}

impl SessionIssuer {
    /// The issuer over `ports` with the lifetimes of `settings`.
    #[must_use]
    pub const fn new(ports: SessionPorts, settings: SessionSettings) -> Self {
        Self { ports, settings }
    }

    /// Opens a session for `user` and its first refresh token, and signs the access token.
    ///
    /// The token is stored before the session: a failure between the two leaves a token without a
    /// session, which nobody holds and nobody can use.
    ///
    /// # Errors
    ///
    /// [`SignInError::Failed`] when the store or the signer fails.
    pub async fn open(
        &self,
        user: &User,
        request: &SignInRequest,
    ) -> Result<(Uuid, IssuedTokens), SignInError> {
        self.open_for(user, &request.client, request.remember_me)
            .await
            .map_err(failed_or_invalid)
    }

    /// Opens a session for `user` from `client`, as [`Self::open`] does for a sign-in, for a caller
    /// that has no password request: the completion of a second factor.
    ///
    /// # Errors
    ///
    /// [`SignInFailure`] when the store or the signer fails.
    pub async fn open_for(
        &self,
        user: &User,
        client: &ClientContext,
        remember_me: bool,
    ) -> Result<(Uuid, IssuedTokens), SignInFailure> {
        let prepared = self
            .prepare(user, remember_me, client)
            .map_err(SignInFailure::Signing)?;
        let stored = self
            .ports
            .sessions
            .open_session(
                &prepared.session,
                &prepared.refresh_token,
                user.password_hash(),
                user.is_two_factor_enabled(),
            )
            .await
            .map_err(SignInFailure::Sessions)?;
        if !stored {
            return Err(SignInFailure::CredentialsChanged);
        }
        Ok((prepared.session_id, prepared.tokens))
    }

    /// Builds the session of `user` with its first refresh token and signs the access token,
    /// without storing anything: the caller stores the rows, so that they commit with its own.
    /// [`Self::open_for`] stores them one after the other.
    ///
    /// # Errors
    ///
    /// [`IssueFailed`] when the access token cannot be signed.
    pub fn prepare(
        &self,
        user: &User,
        remember_me: bool,
        client: &ClientContext,
    ) -> Result<PreparedSession, IssueFailed> {
        let now = self.ports.clock.now();
        let session_id = self.ports.ids.generate();
        let secret = self.ports.tokens.generate_url_safe(REFRESH_SECRET_BYTES);
        let access_token = self
            .ports
            .access_tokens
            .issue(&user.id().to_string(), &session_id.to_string())?;
        Ok(PreparedSession {
            session_id,
            session: self.session(user, session_id, (client, remember_me), now),
            refresh_token: self.refresh_token(user, session_id, &secret, now),
            tokens: IssuedTokens {
                access_token,
                refresh_token: secret,
            },
        })
    }

    /// Stores the step that waits for the second factor of `user` and returns its identifier.
    ///
    /// # Errors
    ///
    /// [`SignInError::Failed`] when the store fails.
    pub async fn begin_two_factor(
        &self,
        user: &User,
        request: &SignInRequest,
    ) -> Result<String, SignInError> {
        self.begin_two_factor_for(user, request.remember_me)
            .await
            .map_err(failed_or_invalid)
    }

    /// Stores the step that waits for the second factor of `user`, as [`Self::begin_two_factor`]
    /// does, for a caller that has no password request: the social sign-in.
    ///
    /// # Errors
    ///
    /// [`SignInFailure`] when the store fails.
    pub async fn begin_two_factor_for(
        &self,
        user: &User,
        remember_me: bool,
    ) -> Result<String, SignInFailure> {
        let now = self.ports.clock.now();
        let mut pending = PendingTwoFactor::begin(
            self.ports.ids.generate().to_string(),
            user.id().to_string(),
            now,
        );
        pending.expires_at = after(now, self.settings.pending_two_factor_ttl);
        if remember_me {
            pending = pending.with_remember_me();
        }
        let stored = self
            .ports
            .sessions
            .save_pending_two_factor_if_password(&pending, user.password_hash())
            .await
            .map_err(SignInFailure::Sessions)?;
        if !stored {
            return Err(SignInFailure::CredentialsChanged);
        }
        Ok(pending.id)
    }

    fn refresh_token(
        &self,
        user: &User,
        session_id: Uuid,
        secret: &str,
        now: SystemTime,
    ) -> RefreshToken {
        RefreshToken::issue(
            self.ports.ids.generate().to_string(),
            session_id.to_string(),
            user.id().to_string(),
            self.ports.hashes.digest(secret),
            after(now, self.settings.refresh_token_lifetime),
        )
    }

    fn session(
        &self,
        user: &User,
        session_id: Uuid,
        (client, remember_me): (&ClientContext, bool),
        now: SystemTime,
    ) -> Session {
        let ttl = if remember_me {
            self.settings.remember_me_session_ttl
        } else {
            self.settings.standard_session_ttl
        };
        Session::open(
            session_id.to_string(),
            user.id().to_string(),
            client.clone(),
            (now, after(now, ttl)),
            remember_me,
        )
    }
}

/// A password that changed during the sign-in is answered as a wrong password, which does not say
/// why; every other failure stays a failure.
fn failed_or_invalid(failure: SignInFailure) -> SignInError {
    match failure {
        SignInFailure::CredentialsChanged => SignInError::InvalidCredentials,
        other @ (SignInFailure::Users(_)
        | SignInFailure::Sessions(_)
        | SignInFailure::Hashing(_)
        | SignInFailure::Signing(_)) => SignInError::Failed(other),
    }
}

/// `time` and `ttl` later; a time past the end of the calendar stays where it is.
fn after(time: SystemTime, ttl: Duration) -> SystemTime {
    time.checked_add(ttl).unwrap_or(time)
}
