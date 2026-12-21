//! The unit of work of turning two-factor authentication on and off.
//!
//! Turning it on stores the account, replaces the recovery codes, revokes the other sessions and
//! appends the outbox rows of the events in one transaction; turning it off stores the account,
//! deletes the recovery codes and appends the outbox rows. The read cache of the account is
//! forgotten once the transaction is committed.

use async_trait::async_trait;
use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::persistence::{UnitOfWork, outbox};
use sqlx::{PgConnection, PgPool};
use user_domain::session::RevocationReason;
use user_domain::two_factor::{Enabling, EnablingEvents, EnrollmentError, TwoFactorEnrollment};
use user_domain::user::{SavedUser, User, UserRepositoryError};

use super::{recovery_codes, sessions, users::PgUserRepository};
use crate::cache::CachedUserRepository;

/// The two-factor changes over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgTwoFactorEnrollment {
    pool: PgPool,
    users: PgUserRepository,
    cache: CachedUserRepository,
}

impl PgTwoFactorEnrollment {
    /// The store over `pool`; `cache` forgets the keys of the account once a change is committed.
    #[must_use]
    pub fn new(pool: PgPool, cache: CachedUserRepository) -> Self {
        Self {
            users: PgUserRepository::new(pool.clone()),
            pool,
            cache,
        }
    }

    async fn turn_on(
        &self,
        enabling: &Enabling<'_>,
        events: EnablingEvents<'_>,
    ) -> Result<(), EnrollmentError> {
        let user_id = enabling.user.id().to_string();
        let mut work = UnitOfWork::begin(&self.pool).await.map_err(unavailable)?;
        // The row is locked before anything is written: a second confirmation of the same account
        // waits here, sees the state of the first once it has committed and is refused, so one
        // account never hands out two sets of recovery codes.
        let current: Option<bool> =
            sqlx::query_scalar("SELECT two_factor_enabled FROM users WHERE id = $1 FOR UPDATE")
                .bind(enabling.user.id().as_uuid())
                .fetch_optional(work.connection())
                .await
                .map_err(unavailable)?;
        match current {
            Some(false) => {}
            Some(true) => return Err(EnrollmentError::AlreadyEnabled),
            None => return Err(EnrollmentError::Unavailable),
        }
        let saved = save_enabled(&self.users, work.connection(), enabling.user).await?;
        recovery_codes::replace_on(work.connection(), &user_id, enabling.codes)
            .await
            .map_err(unavailable)?;
        let revoked = sessions::revoke_on(
            work.connection(),
            &user_id,
            enabling.keep_session_id,
            enabling.at,
            RevocationReason::TwoFactorEnabled,
        )
        .await
        .map_err(unavailable)?;
        outbox::append(work.connection(), &events(revoked)?)
            .await
            .map_err(unavailable)?;
        work.commit().await.map_err(unavailable)?;
        self.cache
            .forget(enabling.user, saved.previous_email.as_deref())
            .await;
        Ok(())
    }

    async fn turn_off(&self, user: &User, events: &[OutboxMessage]) -> Result<(), EnrollmentError> {
        let mut work = UnitOfWork::begin(&self.pool).await.map_err(unavailable)?;
        let saved = self
            .users
            .update_on(work.connection(), user)
            .await
            .map_err(failed)?;
        recovery_codes::delete_on(work.connection(), &user.id().to_string())
            .await
            .map_err(unavailable)?;
        outbox::append(work.connection(), events)
            .await
            .map_err(unavailable)?;
        work.commit().await.map_err(unavailable)?;
        self.cache
            .forget(user, saved.previous_email.as_deref())
            .await;
        Ok(())
    }
}

/// Saves the account that turns the factor on and sets its replay watermark to the one of the
/// confirming code. The save never moves the watermark back for the same secret, and an old
/// value can be ahead: it belongs to the secret that is gone.
async fn save_enabled(
    users: &PgUserRepository,
    connection: &mut PgConnection,
    user: &User,
) -> Result<SavedUser, EnrollmentError> {
    let saved = users.update_on(connection, user).await.map_err(failed)?;
    sqlx::query("UPDATE users SET last_accepted_totp_timestep = $2 WHERE id = $1")
        .bind(user.id().as_uuid())
        .bind(user.last_accepted_totp_timestep())
        .execute(connection)
        .await
        .map_err(unavailable)?;
    Ok(saved)
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the function is the argument of `map_err`, which hands the error over by value"
)]
fn unavailable(error: sqlx::Error) -> EnrollmentError {
    tracing::warn!(%error, "a two-factor change could not be stored");
    EnrollmentError::Unavailable
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the function is the argument of `map_err`, which hands the error over by value"
)]
fn failed(error: UserRepositoryError) -> EnrollmentError {
    tracing::warn!(%error, "a two-factor change could not be stored");
    EnrollmentError::Unavailable
}

#[async_trait]
impl TwoFactorEnrollment for PgTwoFactorEnrollment {
    async fn enable(
        &self,
        enabling: &Enabling<'_>,
        events: EnablingEvents<'_>,
    ) -> Result<(), EnrollmentError> {
        self.turn_on(enabling, events).await
    }

    async fn disable(&self, user: &User, events: &[OutboxMessage]) -> Result<(), EnrollmentError> {
        self.turn_off(user, events).await
    }
}
