//! The removal of an account in one transaction.
//!
//! The row of the user is deleted first: the statement takes the row lock, so of two parallel
//! deletions exactly one removes the row and writes the event, and the other answers "gone". The
//! sessions and the refresh tokens of the user are revoked, the tables that hold only data of the
//! user (pending second-factor steps, recovery codes) are emptied, the registered cleanups run on
//! the same connection, and the outbox rows are written before the commit. The cache keys of the
//! user are forgotten after the commit.

use std::any::Any;
use std::sync::Arc;

use async_trait::async_trait;
use shared_infrastructure::persistence::{UnitOfWork, outbox};
use sqlx::{PgConnection, PgPool};
use user_domain::deletion::{
    AccountRemoval, AccountRemovalError, AccountRemover, DeletionTransaction, REVOCATION_REASON,
    UserDeletionCleanup,
};
use user_domain::user::User;

use super::sessions::revoke_on;
use crate::cache::CachedUserRepository;

/// The row of the user. The statement takes its lock, so of two parallel deletions exactly one
/// counts a removed row; the other answers 0 and its transaction is dropped, which undoes the rest.
const DELETE_USER: &str = "WITH removed AS (DELETE FROM users WHERE id = $1 RETURNING id) \
    SELECT count(*) FROM removed";

/// The tables that hold only data of the user, in one statement of their own. It is a later
/// statement than [`DELETE_USER`] on purpose: a statement of `READ COMMITTED` takes its snapshot
/// when it starts, so it sees what a concurrent writer committed while the user row was locked
/// (a pending second-factor step, a recovery code), which a single statement with the user
/// delete would miss.
const DELETE_OWNED: &str = "WITH pending AS (DELETE FROM pending_two_factor WHERE user_id = $1) \
    DELETE FROM recovery_codes WHERE user_id = $1";

/// The transaction of a deletion, as the cleanups written for PostgreSQL see it.
///
/// A cleanup gets it from [`DeletionTransaction::as_any_mut`] with
/// [`PgDeletionTransaction::of`], and runs its statements on [`PgDeletionTransaction::connection`].
#[derive(Debug)]
pub struct PgDeletionTransaction {
    work: UnitOfWork,
}

impl PgDeletionTransaction {
    /// The PostgreSQL transaction behind `transaction`, or `None` for the transaction of another
    /// adapter.
    pub fn of(transaction: &mut dyn DeletionTransaction) -> Option<&mut Self> {
        transaction.as_any_mut().downcast_mut::<Self>()
    }

    /// The connection of the transaction.
    pub fn connection(&mut self) -> &mut PgConnection {
        self.work.connection()
    }
}

impl DeletionTransaction for PgDeletionTransaction {
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Removes accounts from PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgAccountRemover {
    pool: PgPool,
    cache: Option<CachedUserRepository>,
}

impl PgAccountRemover {
    /// The remover over `pool`; `cache` forgets the keys of a removed user.
    #[must_use]
    pub const fn new(pool: PgPool, cache: CachedUserRepository) -> Self {
        Self {
            pool,
            cache: Some(cache),
        }
    }

    /// The remover of a process that has no cache (the reaper): the entries that the cache holds
    /// for a removed user are display-only and expire by their time to live.
    #[must_use]
    pub const fn uncached(pool: PgPool) -> Self {
        Self { pool, cache: None }
    }

    async fn run(
        &self,
        removal: &AccountRemoval,
        cleanups: &[Arc<dyn UserDeletionCleanup>],
    ) -> Result<(), AccountRemovalError> {
        let work = UnitOfWork::begin(&self.pool)
            .await
            .map_err(|error| unavailable(&error))?;
        let mut transaction = PgDeletionTransaction { work };
        Self::delete_rows(&mut transaction, removal).await?;
        Self::run_cleanups(&mut transaction, &removal.user, cleanups).await?;
        outbox::append(transaction.connection(), &removal.outbox)
            .await
            .map_err(|error| unavailable(&error))?;
        transaction
            .work
            .commit()
            .await
            .map_err(|error| unavailable(&error))?;
        if let Some(cache) = &self.cache {
            cache.forget(&removal.user, None).await;
        }
        Ok(())
    }

    /// Deletes the row of the user, then what depends on it. A row that is not there ends the
    /// removal as [`AccountRemovalError::Gone`]; dropping the transaction rolls it back.
    async fn delete_rows(
        transaction: &mut PgDeletionTransaction,
        removal: &AccountRemoval,
    ) -> Result<(), RowsError> {
        let id = removal.user.id();
        let user_id = id.to_string();
        let connection = transaction.connection();
        let removed: i64 = sqlx::query_scalar(DELETE_USER)
            .bind(id.as_uuid())
            .fetch_one(&mut *connection)
            .await?;
        if removed == 0 {
            return Err(RowsError::Gone);
        }
        sqlx::query(DELETE_OWNED)
            .bind(&user_id)
            .execute(&mut *connection)
            .await?;
        revoke_on(
            connection,
            &user_id,
            None,
            removal.revoked_at,
            REVOCATION_REASON,
        )
        .await?;
        Ok(())
    }

    async fn run_cleanups(
        transaction: &mut PgDeletionTransaction,
        user: &User,
        cleanups: &[Arc<dyn UserDeletionCleanup>],
    ) -> Result<(), AccountRemovalError> {
        for cleanup in cleanups {
            cleanup
                .cleanup(transaction, user)
                .await
                .map_err(AccountRemovalError::Cleanup)?;
        }
        Ok(())
    }
}

/// Why the rows of the user were not deleted.
enum RowsError {
    Gone,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for RowsError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

impl From<RowsError> for AccountRemovalError {
    fn from(error: RowsError) -> Self {
        match error {
            RowsError::Gone => Self::Gone,
            RowsError::Database(error) => unavailable(&error),
        }
    }
}

fn unavailable(error: &sqlx::Error) -> AccountRemovalError {
    tracing::warn!(%error, "an account could not be removed");
    AccountRemovalError::Unavailable
}

#[async_trait]
impl AccountRemover for PgAccountRemover {
    async fn remove(
        &self,
        removal: &AccountRemoval,
        cleanups: &[Arc<dyn UserDeletionCleanup>],
    ) -> Result<(), AccountRemovalError> {
        self.run(removal, cleanups).await
    }
}
