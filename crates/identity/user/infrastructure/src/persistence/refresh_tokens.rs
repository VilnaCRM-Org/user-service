//! The `auth_refresh_tokens` table.
//!
//! The column `token_hash` is `char(64)`: a comparison casts the bound text to `bpchar` so that
//! the unique index serves the lookup. The cast is never `char(64)`: that explicit cast truncates a
//! longer text and so would match it. Each guard is one conditional `UPDATE`; of several parallel
//! writers PostgreSQL's row lock lets one win and the others see an unchanged predicate.

use std::time::SystemTime;

use shared_infrastructure::persistence::UnitOfWork;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row as _};
use time::OffsetDateTime;
use user_domain::session::{RefreshToken, RevocationReason, Session};

use super::sessions::{LOCK_SESSION, reason_of, session_of_prefixed};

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

/// The token with the hash `token_hash` and its session, in one statement, unless either ended
/// before `now`. The columns of the token come first and those of the session follow, aliased.
pub(super) async fn find_with_session(
    pool: &PgPool,
    token_hash: &str,
    now: SystemTime,
) -> Result<Option<(RefreshToken, Session)>, sqlx::Error> {
    sqlx::query(
        "SELECT t.id, t.session_id, t.user_id, t.token_hash, t.rotated_at, t.grace_used, \
         t.revoked_at, t.revoked_reason, t.expires_at, \
         s.id AS s_id, s.user_id AS s_user_id, s.ip_address AS s_ip_address, \
         s.user_agent AS s_user_agent, s.created_at AS s_created_at, \
         s.expires_at AS s_expires_at, s.revoked_at AS s_revoked_at, \
         s.revoked_reason AS s_revoked_reason, s.remember_me AS s_remember_me \
         FROM auth_refresh_tokens t JOIN auth_sessions s ON s.id = t.session_id \
         WHERE t.token_hash = $1::bpchar AND t.expires_at >= $2 AND s.expires_at >= $2",
    )
    .bind(token_hash)
    .bind(OffsetDateTime::from(now))
    .fetch_optional(pool)
    .await?
    .as_ref()
    .map(|row| Ok((token_of(row)?, session_of_prefixed(row, "s_")?)))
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

/// The rotation of a token and the storing of its successor, in one statement (run under the
/// session lock of [`LOCK_SESSION`], which comes first in the lock order of users, sessions, tokens).
///
/// The CTE `rotated` is the guard of [`mark_rotated`]; the successor is inserted and the other
/// active tokens of its session superseded only if the guard let this call win (the rotated token
/// itself is left out of the supersede: all three parts read one snapshot). The answer is whether
/// this call won; a loser changes nothing.
const ROTATE: &str = "WITH rotated AS ( \
        UPDATE auth_refresh_tokens SET rotated_at = $2 \
        WHERE token_hash = $1::bpchar AND rotated_at IS NULL AND revoked_at IS NULL \
        AND expires_at > $2 RETURNING id), \
    stored AS ( \
        INSERT INTO auth_refresh_tokens (id, session_id, user_id, token_hash, rotated_at, \
        grace_used, revoked_at, revoked_reason, expires_at) \
        SELECT $3::varchar, $4::varchar, $5::varchar, $6::bpchar, NULL, false, NULL, NULL, \
        $7::timestamptz WHERE EXISTS (SELECT 1 FROM rotated) RETURNING id), \
    superseded AS ( \
        UPDATE auth_refresh_tokens SET rotated_at = $2, grace_used = true \
        WHERE session_id = $4::varchar AND rotated_at IS NULL AND revoked_at IS NULL \
        AND id <> $3::varchar AND token_hash <> $1::bpchar \
        AND EXISTS (SELECT 1 FROM rotated) RETURNING id) \
    SELECT EXISTS (SELECT 1 FROM rotated) AS won";

/// Rotates `old_token_hash` and stores `successor`, which is a fresh token (neither rotated nor
/// revoked), in one short transaction: the session lock of [`LOCK_SESSION`] (it serialises the rotations of one session: a session can hold several active tokens, and two rotations of different tokens of it would each lock their own token and then wait for the sibling, which PostgreSQL ends with a deadlock error), then [`ROTATE`].
pub(super) async fn rotate(
    pool: &PgPool,
    old_token_hash: &str,
    successor: &RefreshToken,
    at: SystemTime,
) -> Result<bool, sqlx::Error> {
    let mut work = UnitOfWork::begin(pool).await?;
    sqlx::query(LOCK_SESSION)
        .bind(&successor.session_id)
        .execute(work.connection())
        .await?;
    let won = sqlx::query_scalar(ROTATE)
        .bind(old_token_hash)
        .bind(OffsetDateTime::from(at))
        .bind(&successor.id)
        .bind(&successor.session_id)
        .bind(&successor.user_id)
        .bind(&successor.token_hash)
        .bind(OffsetDateTime::from(successor.expires_at))
        .fetch_one(work.connection())
        .await?;
    work.commit().await?;
    Ok(won)
}

/// The grace guard, the successor and the supersede of a reuse, in one statement (run under the
/// session lock of [`LOCK_SESSION`], like [`ROTATE`]).
///
/// The CTE `spent` is the grace guard: the one reuse of a rotated token inside its window is spent
/// once. The successor is inserted and the other active tokens of its session superseded only if
/// the guard let this call win. The answer is whether this call won; a loser changes nothing.
const REUSE_IN_GRACE: &str = "WITH spent AS ( \
        UPDATE auth_refresh_tokens SET grace_used = true \
        WHERE token_hash = $1::bpchar AND rotated_at >= $2 AND grace_used = false \
        AND revoked_at IS NULL AND expires_at > $3 RETURNING id), \
    stored AS ( \
        INSERT INTO auth_refresh_tokens (id, session_id, user_id, token_hash, rotated_at, \
        grace_used, revoked_at, revoked_reason, expires_at) \
        SELECT $4::varchar, $5::varchar, $6::varchar, $7::bpchar, NULL, false, NULL, NULL, \
        $8::timestamptz WHERE EXISTS (SELECT 1 FROM spent) RETURNING id), \
    superseded AS ( \
        UPDATE auth_refresh_tokens SET rotated_at = $3, grace_used = true \
        WHERE session_id = $5::varchar AND rotated_at IS NULL AND revoked_at IS NULL \
        AND id <> $4::varchar AND EXISTS (SELECT 1 FROM spent) RETURNING id) \
    SELECT EXISTS (SELECT 1 FROM spent) AS won";

/// Spends the reuse of `token_hash` and stores `successor`, in one short transaction: the session
/// lock of [`LOCK_SESSION`], then [`REUSE_IN_GRACE`].
pub(super) async fn reuse_in_grace(
    pool: &PgPool,
    token_hash: &str,
    window_started_at: SystemTime,
    successor: &RefreshToken,
    now: SystemTime,
) -> Result<bool, sqlx::Error> {
    let mut work = UnitOfWork::begin(pool).await?;
    sqlx::query(LOCK_SESSION)
        .bind(&successor.session_id)
        .execute(work.connection())
        .await?;
    let won = sqlx::query_scalar(REUSE_IN_GRACE)
        .bind(token_hash)
        .bind(OffsetDateTime::from(window_started_at))
        .bind(OffsetDateTime::from(now))
        .bind(&successor.id)
        .bind(&successor.session_id)
        .bind(&successor.user_id)
        .bind(&successor.token_hash)
        .bind(OffsetDateTime::from(successor.expires_at))
        .fetch_one(work.connection())
        .await?;
    work.commit().await?;
    Ok(won)
}

/// The grace guard alone: the one reuse of a rotated token inside its window is spent once.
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
