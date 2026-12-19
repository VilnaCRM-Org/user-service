//! Sign-out in one transaction: the sessions and refresh tokens are revoked and the outbox rows of
//! the event are written before the commit, so the event exists exactly when the revocation does.

use std::time::SystemTime;

use async_trait::async_trait;
use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::persistence::{UnitOfWork, outbox};
use sqlx::PgPool;
use time::OffsetDateTime;
use user_domain::session::sign_out::AllSessionsEvents;
use user_domain::session::{RevocationReason, RevokedCount, SessionSignOut, SignOutError};

use super::sessions::{REVOKE_SESSION_AND_TOKENS, revoke_on, store_failed};

/// Signs out over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgSessionSignOut {
    pool: PgPool,
}

impl PgSessionSignOut {
    /// The adapter over `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn one(
        &self,
        session_id: &str,
        at: SystemTime,
        outbox: &[OutboxMessage],
    ) -> Result<bool, sqlx::Error> {
        let mut work = UnitOfWork::begin(&self.pool).await?;
        let exists = sqlx::query("SELECT 1 FROM auth_sessions WHERE id = $1")
            .bind(session_id)
            .fetch_optional(&mut *work.connection())
            .await?
            .is_some();
        sqlx::query(REVOKE_SESSION_AND_TOKENS)
            .bind(session_id)
            .bind(OffsetDateTime::from(at))
            .bind(RevocationReason::Logout.as_str())
            .execute(&mut *work.connection())
            .await?;
        if exists {
            outbox::append(work.connection(), outbox).await?;
        }
        work.commit().await?;
        Ok(exists)
    }

    async fn all(
        &self,
        user_id: &str,
        at: SystemTime,
        reason: RevocationReason,
        events: AllSessionsEvents<'_>,
    ) -> Result<RevokedCount, Failure> {
        let mut work = UnitOfWork::begin(&self.pool).await?;
        let revoked = revoke_on(work.connection(), user_id, None, at, reason).await?;
        let messages = events(revoked).map_err(Failure::Events)?;
        outbox::append(work.connection(), &messages).await?;
        work.commit().await?;
        Ok(revoked)
    }
}

/// How a sign-out of every session ended before its commit.
enum Failure {
    Database(sqlx::Error),
    Events(shared_domain::BoxError),
}

impl From<sqlx::Error> for Failure {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

impl From<Failure> for SignOutError {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Database(error) => Self::Store(store_failed(&error)),
            Failure::Events(error) => Self::Event(error),
        }
    }
}

#[async_trait]
impl SessionSignOut for PgSessionSignOut {
    async fn sign_out(
        &self,
        session_id: &str,
        at: SystemTime,
        outbox: &[OutboxMessage],
    ) -> Result<bool, SignOutError> {
        self.one(session_id, at, outbox)
            .await
            .map_err(|error| SignOutError::Store(store_failed(&error)))
    }

    async fn sign_out_all(
        &self,
        user_id: &str,
        at: SystemTime,
        reason: RevocationReason,
        events: AllSessionsEvents<'_>,
    ) -> Result<RevokedCount, SignOutError> {
        self.all(user_id, at, reason, events)
            .await
            .map_err(SignOutError::from)
    }
}
