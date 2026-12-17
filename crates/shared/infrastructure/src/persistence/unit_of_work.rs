//! The unit of work: one PostgreSQL transaction that an aggregate and its outbox rows share.
//!
//! A transaction is the only session-scoped thing a pooler in transaction mode keeps on one server
//! connection, so a unit of work is pooler-safe. It is rolled back when it is dropped without a
//! commit.

use sqlx::{PgConnection, PgPool, Postgres, Transaction};

/// An open transaction. Statements run on [`UnitOfWork::connection`]; nothing is visible to other
/// sessions until [`UnitOfWork::commit`].
#[derive(Debug)]
pub struct UnitOfWork {
    transaction: Transaction<'static, Postgres>,
}

impl UnitOfWork {
    /// Starts a transaction on a connection of `pool`.
    ///
    /// # Errors
    ///
    /// The error of the pool or of the database.
    pub async fn begin(pool: &PgPool) -> Result<Self, sqlx::Error> {
        Ok(Self {
            transaction: pool.begin().await?,
        })
    }

    /// The connection of the transaction: pass it to the repositories that take part in it.
    pub fn connection(&mut self) -> &mut PgConnection {
        &mut self.transaction
    }

    /// Makes every change of the unit of work durable and visible.
    ///
    /// # Errors
    ///
    /// The error of the database; the transaction is then rolled back.
    pub async fn commit(self) -> Result<(), sqlx::Error> {
        self.transaction.commit().await
    }

    /// Discards every change of the unit of work.
    ///
    /// # Errors
    ///
    /// The error of the database.
    pub async fn rollback(self) -> Result<(), sqlx::Error> {
        self.transaction.rollback().await
    }
}

#[cfg(test)]
mod tests;
