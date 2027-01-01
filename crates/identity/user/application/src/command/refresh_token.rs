//! Token refresh (`RefreshTokenCommandHandler`, `RefreshTokenContextResolver`,
//! `RefreshTokenIssuer` and `RefreshTokenTheftDetector` of the PHP service).
//!
//! A refresh token is rotated: presenting it marks it rotated and issues a new access and refresh
//! token of the same session. A rotated token may be presented once more inside the grace window
//! (a second client of the same user that did not see the answer); that reuse supersedes the other
//! tokens of the session. Any other use of a rotated token is theft and revokes the session and
//! every token of it. Every decision that a race can change is one guarded statement of the
//! [`SessionStore`](user_domain::session::SessionStore), so parallel refreshes of one token cannot both win.
//!
//! The handler hands the tokens back, which a command may not do; for that reason it is a use
//! case that the REST and the GraphQL adapter call, not a command on the bus.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::audit;
use shared_domain::{AuditEvent, AuditKind, AuditLog, AuditSubject, Uuid};
use user_domain::access_token::IssueFailed;
use user_domain::session::{
    RefreshToken, RevocationReason, RotationOutcome, Session, SessionStoreError,
};
use user_domain::user::{User, UserRepository, UserRepositoryError};

use super::sign_in::session::{IssuedTokens, SessionPorts};

/// The number of random bytes of the secret of a refresh token.
const REFRESH_SECRET_BYTES: usize = 32;

/// What a client asks for when it refreshes its tokens.
#[derive(Clone, PartialEq, Eq)]
pub struct RefreshTokenRequest {
    /// The refresh token as the client holds it; it is never logged.
    pub refresh_token: String,
    /// The address of the client as the service read it, for the audit line.
    pub client_address: String,
}

impl std::fmt::Debug for RefreshTokenRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RefreshTokenRequest")
            .finish_non_exhaustive()
    }
}

/// The lifetimes of a refresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefreshSettings {
    /// How long a new refresh token lasts.
    pub refresh_token_lifetime: Duration,
    /// How long a rotated token may still be presented once.
    pub grace_window: Duration,
}

/// Why a refresh failed.
#[derive(Debug, thiserror::Error)]
pub enum RefreshError {
    /// The token is unknown, expired, revoked, superseded or replayed, or its session or owner is
    /// gone. The client cannot tell which.
    #[error("Invalid refresh token.")]
    Invalid,
    /// A store or the signer failed.
    #[error("the token refresh failed")]
    Failed(#[source] RefreshFailure),
}

/// What failed behind a [`RefreshError::Failed`].
#[derive(Debug, thiserror::Error)]
pub enum RefreshFailure {
    /// The user store failed.
    #[error("the user store failed")]
    Users(#[source] UserRepositoryError),
    /// The session store failed.
    #[error("the session store failed")]
    Sessions(#[source] SessionStoreError),
    /// The access token could not be signed.
    #[error("the access token could not be signed")]
    Signing(#[source] IssueFailed),
}

impl From<UserRepositoryError> for RefreshError {
    fn from(error: UserRepositoryError) -> Self {
        Self::Failed(RefreshFailure::Users(error))
    }
}

impl From<SessionStoreError> for RefreshError {
    fn from(error: SessionStoreError) -> Self {
        Self::Failed(RefreshFailure::Sessions(error))
    }
}

impl From<IssueFailed> for RefreshError {
    fn from(error: IssueFailed) -> Self {
        Self::Failed(RefreshFailure::Signing(error))
    }
}

/// The token, session and owner that a presented secret leads to, and the address of the client
/// that presents it.
struct Context {
    token: RefreshToken,
    session: Session,
    user: User,
    client_address: String,
}

/// Exchanges refresh tokens for new tokens.
#[derive(Debug, Clone)]
pub struct RefreshTokenHandler {
    users: Arc<dyn UserRepository>,
    ports: SessionPorts,
    settings: RefreshSettings,
    audit: Arc<dyn AuditLog>,
}

impl RefreshTokenHandler {
    /// The handler over the user store and the ports of the session issue, writing its events to
    /// `audit`.
    #[must_use]
    pub fn new(
        users: Arc<dyn UserRepository>,
        ports: SessionPorts,
        settings: RefreshSettings,
        audit: Arc<dyn AuditLog>,
    ) -> Self {
        Self {
            users,
            ports,
            settings,
            audit,
        }
    }

    /// Exchanges the refresh token of `request` for a new pair of tokens.
    ///
    /// # Errors
    ///
    /// [`RefreshError::Invalid`] for a token that may not be used, which includes a replayed one
    /// (its session is revoked first), and [`RefreshError::Failed`] when a store or the signer
    /// fails.
    pub async fn refresh(
        &self,
        request: &RefreshTokenRequest,
    ) -> Result<IssuedTokens, RefreshError> {
        let now = self.ports.clock.now();
        let context = self.resolve(request, now).await?;
        if context.token.is_rotated() {
            self.settle_rotated(&context, now).await
        } else {
            self.settle_active(context, now).await
        }
    }

    /// The token of `request`, its session and its owner, each of which must still be usable.
    /// The token and its session are read in one round trip.
    async fn resolve(
        &self,
        request: &RefreshTokenRequest,
        now: SystemTime,
    ) -> Result<Context, RefreshError> {
        let digest = self.ports.hashes.digest(&request.refresh_token);
        let (token, session) = self
            .ports
            .sessions
            .find_refresh_token_with_session(&digest, now)
            .await?
            .filter(|(token, session)| !token.is_revoked() && session.is_active(now))
            .ok_or(RefreshError::Invalid)?;
        let user = self
            .users
            .find_by_id(&session.user_id)
            .await?
            .ok_or(RefreshError::Invalid)?;
        Ok(Context {
            token,
            session,
            user,
            client_address: request.client_address.clone(),
        })
    }

    /// A token that was not rotated: the guard of `rotate_refresh_token` lets exactly one of
    /// several parallel refreshes win, and the winner stores its successor in the same statement;
    /// the others are judged as the rotated token it now is.
    async fn settle_active(
        &self,
        context: Context,
        now: SystemTime,
    ) -> Result<IssuedTokens, RefreshError> {
        let (secret, successor) = self.successor(&context.user, &context.session, now);
        let rotated = self
            .ports
            .sessions
            .rotate_refresh_token(&context.token.token_hash, &successor, now)
            .await?;
        if rotated {
            return self.answer(&context, secret);
        }
        let token = self.reload(&context.token.token_hash, now).await?;
        self.settle_rotated(&Context { token, ..context }, now)
            .await
    }

    /// The token as stored now, for a refresh that lost the race to rotate it.
    async fn reload(
        &self,
        token_hash: &str,
        now: SystemTime,
    ) -> Result<RefreshToken, RefreshError> {
        self.ports
            .sessions
            .find_refresh_token(token_hash, now)
            .await?
            .filter(|token| !token.is_revoked())
            .ok_or(RefreshError::Invalid)
    }

    /// A token that was rotated: a reuse inside the grace window, or theft.
    async fn settle_rotated(
        &self,
        context: &Context,
        now: SystemTime,
    ) -> Result<IssuedTokens, RefreshError> {
        let siblings = self
            .ports
            .sessions
            .refresh_tokens_of_session(&context.session.id)
            .await?;
        match context
            .token
            .assess(&siblings, now, self.settings.grace_window)
        {
            RotationOutcome::GraceReuse => self.reuse_in_grace(context, now).await,
            RotationOutcome::Theft(reason) => {
                Err(self.revoke_for_theft(context, reason, now).await)
            }
            RotationOutcome::Rotate => Err(RefreshError::Invalid),
        }
    }

    /// Spends the one reuse of the token and stores its successor, in one transaction of the store
    /// under the session lock; the guard lets exactly one of several parallel reuses win, and the
    /// loser has presented a token whose reuse is spent: theft.
    async fn reuse_in_grace(
        &self,
        context: &Context,
        now: SystemTime,
    ) -> Result<IssuedTokens, RefreshError> {
        let window_started_at = now
            .checked_sub(self.settings.grace_window)
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let (secret, successor) = self.successor(&context.user, &context.session, now);
        let spent = self
            .ports
            .sessions
            .reuse_refresh_token_in_grace(
                &context.token.token_hash,
                window_started_at,
                &successor,
                now,
            )
            .await?;
        if spent {
            self.answer(context, secret)
        } else {
            Err(self
                .revoke_for_theft(context, RevocationReason::DoubleGraceUse, now)
                .await)
        }
    }

    /// Revokes the session and every token of it, records the theft and answers as for any other
    /// invalid token. A store that fails while revoking is the error instead.
    async fn revoke_for_theft(
        &self,
        context: &Context,
        reason: RevocationReason,
        now: SystemTime,
    ) -> RefreshError {
        if let Err(error) = self
            .ports
            .sessions
            .revoke_session_and_tokens(&context.session.id, now, reason)
            .await
        {
            return error.into();
        }
        let event = audit_event(AuditKind::TokenRefreshReuse, context);
        self.audit.record(&event.with_reason(reason.as_str()));
        RefreshError::Invalid
    }

    /// A new secret for the session and the token that stores its digest.
    fn successor(&self, user: &User, session: &Session, now: SystemTime) -> (String, RefreshToken) {
        let secret = self.ports.tokens.generate(REFRESH_SECRET_BYTES);
        let token = RefreshToken::issue(
            self.ports.ids.generate().to_string(),
            session.id.clone(),
            user.id().to_string(),
            self.ports.hashes.digest(&secret),
            now.checked_add(self.settings.refresh_token_lifetime)
                .unwrap_or(now),
        );
        (secret, token)
    }

    /// Signs the access token for the stored successor and records the refresh.
    fn answer(&self, context: &Context, secret: String) -> Result<IssuedTokens, RefreshError> {
        let access_token = self
            .ports
            .access_tokens
            .issue(&context.user.id().to_string(), &context.session.id)?;
        self.audit
            .record(&audit_event(AuditKind::TokenRefresh, context));
        Ok(IssuedTokens {
            access_token,
            refresh_token: secret,
        })
    }
}

/// The event of `kind` about the session, from the address of the client that presents the token:
/// the session may have been opened from another one.
fn audit_event(kind: AuditKind, context: &Context) -> AuditEvent {
    let event = AuditEvent::new(kind, AuditSubject::User(context.user.id()));
    let event = match Uuid::parse(&context.session.id) {
        Ok(id) => event.with_session(id),
        Err(_not_a_uuid) => event,
    };
    audit::from_address(event, &context.client_address)
}

#[cfg(test)]
pub(crate) mod doubles;
#[cfg(test)]
mod tests;
