//! The `recovery_codes` table and the TOTP replay guard on `users`.
//!
//! Spending a code is one conditional `UPDATE` of `used_at`, and advancing the time step is one
//! conditional `UPDATE` of `last_accepted_totp_timestep`: of several parallel attempts with the
//! same code, the affected-row count is 1 for exactly one of them. Replacing a batch is a delete and
//! one insert from arrays, in a transaction: [`replace_on`] runs on the connection of the caller's
//! transaction, and the store opens its own for the port method.

use std::time::SystemTime;

use shared_domain::Uuid;
use shared_infrastructure::persistence::UnitOfWork;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row as _};
use time::OffsetDateTime;
use user_domain::two_factor::{RecoveryCode, TwoFactorStore, TwoFactorStoreError};

/// Locks the row of the user and reads whether two-factor authentication is on; an id that is not
/// a UUID matches no row.
const LOCK_USER_FOR_CODES: &str = "SELECT two_factor_enabled FROM users WHERE id = CASE WHEN \
    $1::varchar ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' \
    THEN $1::varchar::uuid END FOR UPDATE";

/// The recovery codes and the replay guard over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgTwoFactorStore {
    pool: PgPool,
}

impl PgTwoFactorStore {
    /// The store over `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn replace(&self, user_id: &str, codes: &[RecoveryCode]) -> Result<(), sqlx::Error> {
        // The delete and the insert are atomic only inside a transaction, and two replacements
        // would still leave both batches valid under READ COMMITTED (each delete misses the rows
        // that the other inserts), so the row of the user is locked first: the second replacement
        // starts when the first has committed and deletes its batch.
        let mut work = UnitOfWork::begin(&self.pool).await?;
        let two_factor_enabled: Option<bool> = sqlx::query_scalar(LOCK_USER_FOR_CODES)
            .bind(user_id)
            .fetch_optional(work.connection())
            .await?;
        if two_factor_enabled != Some(true) {
            return Err(sqlx::Error::RowNotFound);
        }
        replace_on(work.connection(), user_id, codes).await?;
        work.commit().await
    }

    async fn find(&self, user_id: &str) -> Result<Vec<RecoveryCode>, sqlx::Error> {
        sqlx::query(
            "SELECT id, user_id, code_hash, used_at FROM recovery_codes \
             WHERE user_id = $1 ORDER BY id",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(code_of)
        .collect()
    }

    async fn count_unused(&self, user_id: &str) -> Result<u64, sqlx::Error> {
        let count: i64 = sqlx::query(
            "SELECT count(*) AS unused FROM recovery_codes \
             WHERE user_id = $1 AND used_at IS NULL",
        )
        .bind(user_id)
        .fetch_one(&self.pool)
        .await?
        .try_get("unused")?;
        Ok(u64::try_from(count).unwrap_or_default())
    }

    async fn mark_used(&self, id: &str, used_at: SystemTime) -> Result<bool, sqlx::Error> {
        sqlx::query("UPDATE recovery_codes SET used_at = $2 WHERE id = $1 AND used_at IS NULL")
            .bind(id)
            .bind(OffsetDateTime::from(used_at))
            .execute(&self.pool)
            .await
            .map(|done| done.rows_affected() > 0)
    }

    async fn delete(&self, user_id: &str) -> Result<u64, sqlx::Error> {
        let mut connection = self.pool.acquire().await?;
        delete_on(&mut connection, user_id).await
    }

    async fn advance(&self, user_id: &str, timestep: i64) -> Result<bool, sqlx::Error> {
        let Ok(user_id) = Uuid::parse(user_id) else {
            return Ok(false);
        };
        sqlx::query(
            "UPDATE users SET last_accepted_totp_timestep = $2 \
             WHERE id = $1 AND (last_accepted_totp_timestep IS NULL \
             OR last_accepted_totp_timestep < $2)",
        )
        .bind(user_id.as_uuid())
        .bind(timestep)
        .execute(&self.pool)
        .await
        .map(|done| done.rows_affected() > 0)
    }
}

/// Replaces the codes of `user_id` by `codes` on `connection`, which must be that of a transaction.
///
/// The old rows are deleted, then every new row is inserted from arrays in a second statement.
/// The two are not one statement on purpose: the order in which the parts of a statement with
/// data-modifying CTEs run is not defined, and all of them see one snapshot, so a replacement
/// that reuses the id of an old code would meet the old row. The second statement sees the delete.
///
/// # Errors
///
/// The error of the database.
pub async fn replace_on(
    connection: &mut PgConnection,
    user_id: &str,
    codes: &[RecoveryCode],
) -> Result<(), sqlx::Error> {
    let ids: Vec<&str> = codes.iter().map(|code| code.id.as_str()).collect();
    let hashes: Vec<&str> = codes.iter().map(|code| code.code_hash.as_str()).collect();
    let used: Vec<Option<OffsetDateTime>> = codes
        .iter()
        .map(|code| code.used_at.map(OffsetDateTime::from))
        .collect();
    delete_on(connection, user_id).await?;
    sqlx::query(
        "INSERT INTO recovery_codes (id, user_id, code_hash, used_at) \
         SELECT id, $1::varchar, code_hash, used_at \
         FROM unnest($2::varchar[], $3::text[], $4::timestamptz[]) AS new(id, code_hash, used_at)",
    )
    .bind(user_id)
    .bind(&ids)
    .bind(&hashes)
    .bind(&used)
    .execute(connection)
    .await
    .map(|_replaced| ())
}

/// Deletes the codes of `user_id` on `connection` and answers how many there were.
///
/// # Errors
///
/// The error of the database.
pub async fn delete_on(connection: &mut PgConnection, user_id: &str) -> Result<u64, sqlx::Error> {
    sqlx::query("DELETE FROM recovery_codes WHERE user_id = $1")
        .bind(user_id)
        .execute(connection)
        .await
        .map(|done| done.rows_affected())
}

fn code_of(row: &PgRow) -> Result<RecoveryCode, sqlx::Error> {
    let used_at: Option<OffsetDateTime> = row.try_get("used_at")?;
    Ok(RecoveryCode {
        id: row.try_get("id")?,
        user_id: row.try_get("user_id")?,
        code_hash: row.try_get("code_hash")?,
        used_at: used_at.map(SystemTime::from),
    })
}

/// Logs the cause and gives the port's opaque error.
fn unavailable(error: &sqlx::Error) -> TwoFactorStoreError {
    tracing::error!(%error, "the two-factor store failed");
    TwoFactorStoreError
}

#[async_trait::async_trait]
impl TwoFactorStore for PgTwoFactorStore {
    async fn replace_recovery_codes(
        &self,
        user_id: &str,
        codes: &[RecoveryCode],
    ) -> Result<(), TwoFactorStoreError> {
        self.replace(user_id, codes)
            .await
            .map_err(|error| unavailable(&error))
    }

    async fn find_recovery_codes(
        &self,
        user_id: &str,
    ) -> Result<Vec<RecoveryCode>, TwoFactorStoreError> {
        self.find(user_id)
            .await
            .map_err(|error| unavailable(&error))
    }

    async fn count_unused_recovery_codes(&self, user_id: &str) -> Result<u64, TwoFactorStoreError> {
        self.count_unused(user_id)
            .await
            .map_err(|error| unavailable(&error))
    }

    async fn mark_recovery_code_used(
        &self,
        id: &str,
        used_at: SystemTime,
    ) -> Result<bool, TwoFactorStoreError> {
        self.mark_used(id, used_at)
            .await
            .map_err(|error| unavailable(&error))
    }

    async fn delete_recovery_codes(&self, user_id: &str) -> Result<u64, TwoFactorStoreError> {
        self.delete(user_id)
            .await
            .map_err(|error| unavailable(&error))
    }

    async fn advance_totp_timestep(
        &self,
        user_id: &str,
        timestep: i64,
    ) -> Result<bool, TwoFactorStoreError> {
        self.advance(user_id, timestep)
            .await
            .map_err(|error| unavailable(&error))
    }
}
