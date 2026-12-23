//! The fingerprints of the application keys that a database was first used with.
//!
//! `settle` is two statements without a transaction, and no order of two processes breaks it: a
//! row is only ever inserted, or replaced by a caller that may accept the change, and what is
//! compared is what the table holds afterwards.

use sqlx::PgPool;
use time::OffsetDateTime;

/// What the table says about a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyStanding {
    /// The key is the one that the database was used with, or the first one, which is now recorded.
    Known,
    /// The key replaced the recorded one, because the caller accepted the change.
    Replaced,
    /// The database was used with another key.
    Changed,
}

/// The table `key_fingerprints`.
#[derive(Debug, Clone)]
pub struct PgKeyFingerprints {
    pool: PgPool,
}

impl PgKeyFingerprints {
    /// The table behind `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Records `fingerprint` as the one of the key `name` when none is recorded, or when `accept`
    /// is set and another one is, and says how the key stands.
    ///
    /// # Errors
    ///
    /// Returns the error of the database.
    pub async fn settle(
        &self,
        name: &str,
        fingerprint: &str,
        accept: bool,
    ) -> Result<KeyStanding, sqlx::Error> {
        let before = self.recorded(name).await?;
        sqlx::query(
            "INSERT INTO key_fingerprints (name, fingerprint, recorded_at) VALUES ($1, $2, $3) \
             ON CONFLICT (name) DO UPDATE SET fingerprint = $2, recorded_at = $3 \
             WHERE $4 AND key_fingerprints.fingerprint <> $2",
        )
        .bind(name)
        .bind(fingerprint)
        .bind(OffsetDateTime::now_utc())
        .bind(accept)
        .execute(&self.pool)
        .await?;
        let after = self.recorded(name).await?;
        Ok(if after.as_deref() != Some(fingerprint) {
            KeyStanding::Changed
        } else if before.is_none_or(|before| before == fingerprint) {
            KeyStanding::Known
        } else {
            KeyStanding::Replaced
        })
    }

    async fn recorded(&self, name: &str) -> Result<Option<String>, sqlx::Error> {
        sqlx::query_scalar("SELECT fingerprint FROM key_fingerprints WHERE name = $1")
            .bind(name)
            .fetch_optional(&self.pool)
            .await
    }
}
