//! The unit of work of turning two-factor authentication on and off.
//!
//! Turning it on stores the second factor, replaces the recovery codes, revokes the other sessions
//! and appends the outbox rows of the events in one transaction; turning it off stores the factor,
//! deletes the recovery codes and appends the outbox rows. Only the columns of the second factor are
//! written: the copy of the account was read before the transaction, so the row is locked first
//! and a change is refused when its password is no longer the one of that copy. The read cache of
//! the account is forgotten once the transaction is committed.

use async_trait::async_trait;
use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::persistence::{UnitOfWork, outbox};
use sqlx::{PgConnection, PgPool};
use user_domain::session::RevocationReason;
use user_domain::two_factor::{
    Enabling, EnablingEvents, EnrollmentError, RecoveryCode, TwoFactorEnrollment,
};
use user_domain::user::User;

use super::{recovery_codes, sessions};
use crate::cache::CachedUserRepository;

/// Locks the row of the account first in the transaction and reads what the change is checked
/// against.
const LOCK_ACCOUNT: &str =
    "SELECT email, password, two_factor_enabled FROM users WHERE id = $1 FOR UPDATE";

/// The columns that a two-factor change owns.
const UPDATE_FACTOR: &str = "UPDATE users SET two_factor_enabled = $2, two_factor_secret = $3, \
    last_accepted_totp_timestep = $4 WHERE id = $1";

/// The row of the account as it is under its lock.
#[derive(Debug, sqlx::FromRow)]
struct LockedAccount {
    email: String,
    password: String,
    two_factor_enabled: bool,
}

/// The two-factor changes over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgTwoFactorEnrollment {
    pool: PgPool,
    cache: CachedUserRepository,
}

impl PgTwoFactorEnrollment {
    /// The store over `pool`; `cache` forgets the keys of the account once a change is committed.
    #[must_use]
    pub const fn new(pool: PgPool, cache: CachedUserRepository) -> Self {
        Self { pool, cache }
    }

    async fn turn_on(
        &self,
        enabling: &Enabling<'_>,
        events: EnablingEvents<'_>,
    ) -> Result<(), EnrollmentError> {
        let user_id = enabling.user.id().to_string();
        let mut work = UnitOfWork::begin(&self.pool).await.map_err(unavailable)?;
        let current = store_new_factor(work.connection(), enabling.user).await?;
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
            .forget(enabling.user, Some(current.email.as_str()))
            .await;
        Ok(())
    }

    async fn store_secret(&self, user: &User) -> Result<(), EnrollmentError> {
        let mut work = UnitOfWork::begin(&self.pool).await.map_err(unavailable)?;
        let current = store_new_factor(work.connection(), user).await?;
        work.commit().await.map_err(unavailable)?;
        self.cache.forget(user, Some(current.email.as_str())).await;
        Ok(())
    }

    async fn store_codes(
        &self,
        user: &User,
        codes: &[RecoveryCode],
    ) -> Result<(), EnrollmentError> {
        let mut work = UnitOfWork::begin(&self.pool).await.map_err(unavailable)?;
        let current = lock_account(work.connection(), user).await?;
        if !current.two_factor_enabled {
            return Err(EnrollmentError::NotEnabled);
        }
        if current.password != user.password_hash() {
            return Err(EnrollmentError::CredentialsChanged);
        }
        recovery_codes::replace_on(work.connection(), &user.id().to_string(), codes)
            .await
            .map_err(unavailable)?;
        work.commit().await.map_err(unavailable)
    }

    async fn turn_off(&self, user: &User, events: &[OutboxMessage]) -> Result<(), EnrollmentError> {
        let mut work = UnitOfWork::begin(&self.pool).await.map_err(unavailable)?;
        let current = lock_account(work.connection(), user).await?;
        write_factor(work.connection(), user, &current).await?;
        recovery_codes::delete_on(work.connection(), &user.id().to_string())
            .await
            .map_err(unavailable)?;
        outbox::append(work.connection(), events)
            .await
            .map_err(unavailable)?;
        work.commit().await.map_err(unavailable)?;
        self.cache.forget(user, Some(current.email.as_str())).await;
        Ok(())
    }
}

/// Locks the row of the account of `user`; an account that is gone is a failure.
async fn lock_account(
    connection: &mut PgConnection,
    user: &User,
) -> Result<LockedAccount, EnrollmentError> {
    sqlx::query_as(LOCK_ACCOUNT)
        .bind(user.id().as_uuid())
        .fetch_optional(connection)
        .await
        .map_err(unavailable)?
        .ok_or(EnrollmentError::Unavailable)
}

/// Stores the factor that `user` turns on and answers the row as it was. The row is locked before
/// anything is written: a second confirmation of the same account waits here, sees the state of the
/// first once it has committed and is refused, so one account never hands out two sets of recovery
/// codes.
async fn store_new_factor(
    connection: &mut PgConnection,
    user: &User,
) -> Result<LockedAccount, EnrollmentError> {
    let current = lock_account(connection, user).await?;
    if current.two_factor_enabled {
        return Err(EnrollmentError::AlreadyEnabled);
    }
    write_factor(connection, user, &current).await?;
    Ok(current)
}

/// Writes the second factor of `user` on the locked row, unless the password of the row is no
/// longer the one of `user`. The replay watermark is taken as it is: a new secret starts at the
/// step of its confirming code, and a removed one has none.
async fn write_factor(
    connection: &mut PgConnection,
    user: &User,
    current: &LockedAccount,
) -> Result<(), EnrollmentError> {
    if current.password != user.password_hash() {
        return Err(EnrollmentError::CredentialsChanged);
    }
    sqlx::query(UPDATE_FACTOR)
        .bind(user.id().as_uuid())
        .bind(user.is_two_factor_enabled())
        .bind(user.two_factor_secret())
        .bind(user.last_accepted_totp_timestep())
        .execute(connection)
        .await
        .map(|_updated| ())
        .map_err(unavailable)
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the function is the argument of `map_err`, which hands the error over by value"
)]
fn unavailable(error: sqlx::Error) -> EnrollmentError {
    tracing::warn!(%error, "a two-factor change could not be stored");
    EnrollmentError::Unavailable
}

#[async_trait]
impl TwoFactorEnrollment for PgTwoFactorEnrollment {
    async fn set_up(&self, user: &User) -> Result<(), EnrollmentError> {
        self.store_secret(user).await
    }

    async fn replace_codes(
        &self,
        user: &User,
        codes: &[RecoveryCode],
    ) -> Result<(), EnrollmentError> {
        self.store_codes(user, codes).await
    }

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
