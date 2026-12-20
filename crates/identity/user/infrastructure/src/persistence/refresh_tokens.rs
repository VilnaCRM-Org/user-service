//! The `auth_refresh_tokens` table.
//!
//! The column `token_hash` is `char(64)`: a comparison casts the bound text to `bpchar` so that
//! the unique index serves the lookup. The cast is never `char(64)`: that explicit cast truncates a
//! longer text and so would match it. Each guard is one conditional `UPDATE`; of several parallel
//! writers PostgreSQL's row lock lets one win and the others see an unchanged predicate.

use std::time::SystemTime;

use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row as _};
use time::OffsetDateTime;
use user_domain::session::{RefreshToken, RevocationReason};

use super::sessions::reason_of;

/// The columns of a token, in the order every `SELECT` of this file lists them.
macro_rules! token_columns {
    () => {
        "id, session_id, user_id, token_hash, rotated_at, grace_used, revoked_at, revoked_reason, \
         expires_at"
    };
}

/// Stores a new refresh token on `executor`, which is a pool or the connection of a transaction.
pub(super) async fn insert<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    token: &RefreshToken,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO auth_refresh_tokens (id, session_id, user_id, token_hash, rotated_at, \
         grace_used, revoked_at, revoked_reason, expires_at) \
         VALUES ($1, $2, $3, $4::bpchar, $5, $6, $7, $8, $9)",
    )
    .bind(&token.id)
    .bind(&token.session_id)
    .bind(&token.user_id)
    .bind(&token.token_hash)
    .bind(token.rotated_at.map(OffsetDateTime::from))
    .bind(token.grace_used)
    .bind(token.revoked_at.map(OffsetDateTime::from))
    .bind(token.revoked_reason.map(RevocationReason::as_str))
    .bind(OffsetDateTime::from(token.expires_at))
    .execute(executor)
    .await
    .map(|_inserted| ())
}

/// The token with the hash `token_hash` unless it ended before `now`.
pub(super) async fn find(
    pool: &PgPool,
    token_hash: &str,
    now: SystemTime,
) -> Result<Option<RefreshToken>, sqlx::Error> {
    sqlx::query(concat!(
        "SELECT ",
        token_columns!(),
        " FROM auth_refresh_tokens WHERE token_hash = $1::bpchar AND expires_at >= $2"
    ))
    .bind(token_hash)
    .bind(OffsetDateTime::from(now))
    .fetch_optional(pool)
    .await?
    .as_ref()
    .map(token_of)
    .transpose()
}

/// Every token of a session.
pub(super) async fn of_session(
    pool: &PgPool,
    session_id: &str,
) -> Result<Vec<RefreshToken>, sqlx::Error> {
    sqlx::query(concat!(
        "SELECT ",
        token_columns!(),
        " FROM auth_refresh_tokens WHERE session_id = $1 ORDER BY id"
    ))
    .bind(session_id)
    .fetch_all(pool)
    .await?
    .iter()
    .map(token_of)
    .collect()
}

/// The rotation guard: exactly one of parallel calls for one token answers `true`.
pub(super) async fn mark_rotated(
    pool: &PgPool,
    token_hash: &str,
    at: SystemTime,
) -> Result<bool, sqlx::Error> {
    sqlx::query(
        "UPDATE auth_refresh_tokens SET rotated_at = $2 \
         WHERE token_hash = $1::bpchar AND rotated_at IS NULL AND revoked_at IS NULL \
         AND expires_at > $2",
    )
    .bind(token_hash)
    .bind(OffsetDateTime::from(at))
    .execute(pool)
    .await
    .map(|done| done.rows_affected() > 0)
}

/// The grace guard: the one reuse of a rotated token inside its window is spent once.
pub(super) async fn mark_grace_used(
    pool: &PgPool,
    token_hash: &str,
    window_started_at: SystemTime,
    now: SystemTime,
) -> Result<bool, sqlx::Error> {
    sqlx::query(
        "UPDATE auth_refresh_tokens SET grace_used = true \
         WHERE token_hash = $1::bpchar AND rotated_at >= $2 AND grace_used = false \
         AND revoked_at IS NULL AND expires_at > $3",
    )
    .bind(token_hash)
    .bind(OffsetDateTime::from(window_started_at))
    .bind(OffsetDateTime::from(now))
    .execute(pool)
    .await
    .map(|done| done.rows_affected() > 0)
}

/// Supersedes every active token of the session but one.
pub(super) async fn supersede(
    pool: &PgPool,
    session_id: &str,
    except_token_id: &str,
    at: SystemTime,
) -> Result<u64, sqlx::Error> {
    sqlx::query(
        "UPDATE auth_refresh_tokens SET rotated_at = $3, grace_used = true \
         WHERE session_id = $1 AND rotated_at IS NULL AND revoked_at IS NULL AND id <> $2",
    )
    .bind(session_id)
    .bind(except_token_id)
    .bind(OffsetDateTime::from(at))
    .execute(pool)
    .await
    .map(|done| done.rows_affected())
}

fn token_of(row: &PgRow) -> Result<RefreshToken, sqlx::Error> {
    let rotated_at: Option<OffsetDateTime> = row.try_get("rotated_at")?;
    let revoked_at: Option<OffsetDateTime> = row.try_get("revoked_at")?;
    let expires_at: OffsetDateTime = row.try_get("expires_at")?;
    Ok(RefreshToken {
        id: row.try_get("id")?,
        session_id: row.try_get("session_id")?,
        user_id: row
            .try_get::<Option<String>, _>("user_id")?
            .unwrap_or_default(),
        token_hash: row.try_get("token_hash")?,
        rotated_at: rotated_at.map(SystemTime::from),
        grace_used: row.try_get("grace_used")?,
        revoked_at: revoked_at.map(SystemTime::from),
        revoked_reason: reason_of(row, "revoked_reason")?,
        expires_at: SystemTime::from(expires_at),
    })
}
