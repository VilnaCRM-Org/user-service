//! The `pending_two_factor` table.
//!
//! `consume` is one `DELETE` whose predicate holds the expiry, so correctness never depends on the
//! reaper: of several parallel consumes of one step exactly one deletes the row.

use std::time::SystemTime;

use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row as _};
use time::OffsetDateTime;
use user_domain::session::PendingTwoFactor;

/// Stores a step or replaces the stored step of the same identifier.
pub(super) async fn save(pool: &PgPool, pending: &PendingTwoFactor) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO pending_two_factor (id, user_id, created_at, expires_at, remember_me, \
         failed_attempts) VALUES ($1, $2, $3, $4, $5, $6) \
         ON CONFLICT (id) DO UPDATE SET user_id = EXCLUDED.user_id, \
         created_at = EXCLUDED.created_at, expires_at = EXCLUDED.expires_at, \
         remember_me = EXCLUDED.remember_me, failed_attempts = EXCLUDED.failed_attempts",
    )
    .bind(&pending.id)
    .bind(&pending.user_id)
    .bind(OffsetDateTime::from(pending.created_at))
    .bind(OffsetDateTime::from(pending.expires_at))
    .bind(pending.remember_me)
    .bind(i32::try_from(pending.failed_attempts).unwrap_or(i32::MAX))
    .execute(pool)
    .await
    .map(|_saved| ())
}

/// The step `id` unless it ended before `now`.
pub(super) async fn find(
    pool: &PgPool,
    id: &str,
    now: SystemTime,
) -> Result<Option<PendingTwoFactor>, sqlx::Error> {
    sqlx::query(
        "SELECT id, user_id, created_at, expires_at, remember_me, failed_attempts \
         FROM pending_two_factor WHERE id = $1 AND expires_at >= $2",
    )
    .bind(id)
    .bind(OffsetDateTime::from(now))
    .fetch_optional(pool)
    .await?
    .as_ref()
    .map(pending_of)
    .transpose()
}

/// The consume guard.
pub(super) async fn consume(pool: &PgPool, id: &str, now: SystemTime) -> Result<bool, sqlx::Error> {
    sqlx::query("DELETE FROM pending_two_factor WHERE id = $1 AND expires_at >= $2")
        .bind(id)
        .bind(OffsetDateTime::from(now))
        .execute(pool)
        .await
        .map(|done| done.rows_affected() > 0)
}

/// Counts a wrong code on a live step in one statement and answers the new count.
pub(super) async fn record_failure(
    pool: &PgPool,
    id: &str,
    now: SystemTime,
) -> Result<Option<u32>, sqlx::Error> {
    sqlx::query(
        "UPDATE pending_two_factor SET failed_attempts = LEAST(failed_attempts, 2147483646) + 1 \
         WHERE id = $1 AND expires_at >= $2 RETURNING failed_attempts",
    )
    .bind(id)
    .bind(OffsetDateTime::from(now))
    .fetch_optional(pool)
    .await?
    .map(|row| attempts_of(&row, "failed_attempts"))
    .transpose()
}

/// Removes a step.
pub(super) async fn delete(pool: &PgPool, id: &str) -> Result<bool, sqlx::Error> {
    sqlx::query("DELETE FROM pending_two_factor WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await
        .map(|done| done.rows_affected() > 0)
}

fn attempts_of(row: &PgRow, column: &str) -> Result<u32, sqlx::Error> {
    let attempts: i32 = row.try_get(column)?;
    u32::try_from(attempts).map_err(|error| sqlx::Error::Decode(Box::new(error)))
}

fn pending_of(row: &PgRow) -> Result<PendingTwoFactor, sqlx::Error> {
    let created_at: OffsetDateTime = row.try_get("created_at")?;
    let expires_at: OffsetDateTime = row.try_get("expires_at")?;
    Ok(PendingTwoFactor {
        id: row.try_get("id")?,
        user_id: row.try_get("user_id")?,
        created_at: SystemTime::from(created_at),
        expires_at: SystemTime::from(expires_at),
        remember_me: row.try_get("remember_me")?,
        failed_attempts: attempts_of(row, "failed_attempts")?,
    })
}
