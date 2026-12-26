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
pub(super) async fn save<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    pending: &PendingTwoFactor,
) -> Result<(), sqlx::Error> {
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
    .execute(executor)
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

/// Reserves an attempt on a live step in one statement and answers the new count; the cap is in
/// the predicate, so of parallel reservations at most `max_attempts` find a row.
pub(super) async fn reserve_attempt(
    pool: &PgPool,
    id: &str,
    now: SystemTime,
    max_attempts: u32,
) -> Result<Option<u32>, sqlx::Error> {
    sqlx::query(
        "UPDATE pending_two_factor SET failed_attempts = failed_attempts + 1 \
         WHERE id = $1 AND expires_at >= $2 AND failed_attempts < $3 RETURNING failed_attempts",
    )
    .bind(id)
    .bind(OffsetDateTime::from(now))
    .bind(i32::try_from(max_attempts).unwrap_or(i32::MAX))
    .fetch_optional(pool)
    .await?
    .map(|row| attempts_of(&row, "failed_attempts"))
    .transpose()
}

/// Gives back one reserved attempt, never below none.
pub(super) async fn release_attempt(pool: &PgPool, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE pending_two_factor SET failed_attempts = failed_attempts - 1 \
         WHERE id = $1 AND failed_attempts > 0",
    )
    .bind(id)
    .execute(pool)
    .await
    .map(|_done| ())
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
    Ok(u32::try_from(attempts).unwrap_or_default())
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
