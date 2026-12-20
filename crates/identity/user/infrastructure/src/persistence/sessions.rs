//! The `auth_sessions` table and the store that joins it with the refresh-token and the
//! pending-second-factor tables.
//!
//! Every revocation takes the row locks of the sessions it covers first, ordered by id, and only
//! then runs one statement in which a data-modifying common table expression revokes the sessions
//! and, in the same snapshot, the refresh tokens that belong to them. This is the lock order of
//! `refresh_tokens::rotate` (session row, then token rows): with one global order, a sign-out and
//! a refresh of one session cannot wait for each other (PostgreSQL error 40P01). A common table
//! expression does not order its parts, so the lock is a statement of its own.

use std::time::SystemTime;

use async_trait::async_trait;
use shared_infrastructure::persistence::UnitOfWork;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row as _};
use time::OffsetDateTime;
use user_domain::session::{
    PendingTwoFactor, RefreshToken, RevocationReason, RevokedCount, Session, SessionStore,
    SessionStoreError,
};

use super::{pending_two_factor, refresh_tokens};

/// Locks one session row; the row that answers is the proof that the session exists.
pub(super) const LOCK_SESSION: &str = "SELECT id FROM auth_sessions WHERE id = $1 FOR UPDATE";

/// Locks, ordered by id, the sessions of a user that a revocation can touch: the sessions that are
/// not revoked yet and the revoked ones that still hold an active token (a session revoked alone
/// leaves its tokens), but not the spared session.
const LOCK_SESSIONS_OF_USER: &str = "SELECT id FROM auth_sessions \
    WHERE user_id = $1 AND ($2::varchar IS NULL OR id <> $2) \
    AND (revoked_at IS NULL OR EXISTS (SELECT 1 FROM auth_refresh_tokens t \
         WHERE t.session_id = auth_sessions.id AND t.revoked_at IS NULL)) \
    ORDER BY id FOR UPDATE";

/// Revokes a session and its tokens in one snapshot. Run it after [`LOCK_SESSION`], on the same
/// transaction.
pub(super) const REVOKE_SESSION_AND_TOKENS: &str = "WITH revoked_session AS ( \
        UPDATE auth_sessions SET revoked_at = $2, revoked_reason = $3 \
        WHERE id = $1 AND revoked_at IS NULL RETURNING id) \
    UPDATE auth_refresh_tokens SET revoked_at = $2, revoked_reason = $3 \
    WHERE session_id = $1 AND revoked_at IS NULL";

/// Revokes the sessions of a user, but the spared one, and their tokens. Run it after
/// [`LOCK_SESSIONS_OF_USER`], on the same transaction; `$5` holds the ids that it locked.
const REVOKE_BY_USER: &str = "WITH revoked AS ( \
        UPDATE auth_sessions SET revoked_at = $3, revoked_reason = $4 \
        WHERE user_id = $1 AND revoked_at IS NULL AND ($2::varchar IS NULL OR id <> $2) \
        AND id = ANY($5::varchar[]) \
        RETURNING id), \
    tokens AS ( \
        UPDATE auth_refresh_tokens SET revoked_at = $3, revoked_reason = $4 \
        WHERE revoked_at IS NULL \
        AND id IN (SELECT id FROM auth_refresh_tokens \
                   WHERE session_id IN (SELECT id FROM revoked) \
                   UNION \
                   SELECT id FROM auth_refresh_tokens \
                   WHERE user_id = $1 AND ($2::varchar IS NULL OR session_id <> $2)) \
        RETURNING id) \
    SELECT (SELECT count(*) FROM revoked) AS sessions, (SELECT count(*) FROM tokens) AS tokens";

/// The sessions, refresh tokens and pending second-factor steps over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgSessionStore {
    pool: PgPool,
}

impl PgSessionStore {
    /// The store over `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn insert(&self, session: &Session) -> Result<(), sqlx::Error> {
        insert_session_on(&self.pool, session).await
    }

    async fn find(&self, id: &str, now: SystemTime) -> Result<Option<Session>, sqlx::Error> {
        sqlx::query(
            "SELECT id, user_id, ip_address, user_agent, created_at, expires_at, revoked_at, \
             revoked_reason, remember_me FROM auth_sessions WHERE id = $1 AND expires_at >= $2",
        )
        .bind(id)
        .bind(OffsetDateTime::from(now))
        .fetch_optional(&self.pool)
        .await?
        .as_ref()
        .map(session_of)
        .transpose()
    }

    async fn revoke_one(
        &self,
        id: &str,
        at: SystemTime,
        reason: RevocationReason,
    ) -> Result<bool, sqlx::Error> {
        sqlx::query(
            "UPDATE auth_sessions SET revoked_at = $2, revoked_reason = $3 \
             WHERE id = $1 AND revoked_at IS NULL",
        )
        .bind(id)
        .bind(OffsetDateTime::from(at))
        .bind(reason.as_str())
        .execute(&self.pool)
        .await
        .map(|done| done.rows_affected() > 0)
    }

    async fn revoke_with_tokens(
        &self,
        id: &str,
        at: SystemTime,
        reason: RevocationReason,
    ) -> Result<(), sqlx::Error> {
        let mut work = UnitOfWork::begin(&self.pool).await?;
        revoke_session_on(work.connection(), id, at, reason).await?;
        work.commit().await
    }

    async fn revoke_for_user(
        &self,
        user_id: &str,
        except_session_id: Option<&str>,
        at: SystemTime,
        reason: RevocationReason,
    ) -> Result<RevokedCount, sqlx::Error> {
        let mut work = UnitOfWork::begin(&self.pool).await?;
        let revoked = revoke_on(work.connection(), user_id, except_session_id, at, reason).await?;
        work.commit().await?;
        Ok(revoked)
    }
}

/// Stores a new session on `executor`, which is a pool or the connection of a transaction.
pub(super) async fn insert_session_on<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    session: &Session,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO auth_sessions (id, user_id, ip_address, user_agent, created_at, \
         expires_at, revoked_at, revoked_reason, remember_me) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(&session.id)
    .bind(&session.user_id)
    .bind(&session.ip_address)
    .bind(&session.user_agent)
    .bind(OffsetDateTime::from(session.created_at))
    .bind(OffsetDateTime::from(session.expires_at))
    .bind(session.revoked_at.map(OffsetDateTime::from))
    .bind(session.revoked_reason.map(RevocationReason::as_str))
    .bind(session.remember_me)
    .execute(executor)
    .await
    .map(|_inserted| ())
}

/// Revokes the session `id` and its refresh tokens on `connection`, which is the connection of a
/// transaction: the session row is locked first, then the tokens. Answers whether the session
/// exists.
///
/// # Errors
///
/// The error of the database.
pub(super) async fn revoke_session_on(
    connection: &mut PgConnection,
    id: &str,
    at: SystemTime,
    reason: RevocationReason,
) -> Result<bool, sqlx::Error> {
    let exists = sqlx::query(LOCK_SESSION)
        .bind(id)
        .fetch_optional(&mut *connection)
        .await?
        .is_some();
    sqlx::query(REVOKE_SESSION_AND_TOKENS)
        .bind(id)
        .bind(OffsetDateTime::from(at))
        .bind(reason.as_str())
        .execute(connection)
        .await?;
    Ok(exists)
}

/// Revokes the sessions and the refresh tokens of `user_id` on `connection`, so that the
/// revocation can share the transaction of a larger change. See [`SessionStore::revoke_by_user`].
///
/// The sessions are locked first, ordered by id, and then revoked together with their tokens.
///
/// # Errors
///
/// The error of the database.
pub async fn revoke_on(
    connection: &mut PgConnection,
    user_id: &str,
    except_session_id: Option<&str>,
    at: SystemTime,
    reason: RevocationReason,
) -> Result<RevokedCount, sqlx::Error> {
    let locked: Vec<String> = sqlx::query_scalar(LOCK_SESSIONS_OF_USER)
        .bind(user_id)
        .bind(except_session_id)
        .fetch_all(&mut *connection)
        .await?;
    let row = sqlx::query(REVOKE_BY_USER)
        .bind(user_id)
        .bind(except_session_id)
        .bind(OffsetDateTime::from(at))
        .bind(reason.as_str())
        .bind(&locked)
        .fetch_one(connection)
        .await?;
    Ok(RevokedCount {
        sessions: count_of(&row, "sessions")?,
        refresh_tokens: count_of(&row, "tokens")?,
    })
}

fn count_of(row: &PgRow, column: &str) -> Result<u64, sqlx::Error> {
    let count: i64 = row.try_get(column)?;
    Ok(u64::try_from(count).unwrap_or_default())
}

/// Reads a stored revocation reason.
pub(super) fn reason_of(
    row: &PgRow,
    column: &str,
) -> Result<Option<RevocationReason>, sqlx::Error> {
    row.try_get::<Option<String>, _>(column)?
        .map(|text| RevocationReason::parse(&text))
        .transpose()
        .map_err(|error| sqlx::Error::Decode(Box::new(error)))
}

fn session_of(row: &PgRow) -> Result<Session, sqlx::Error> {
    session_of_prefixed(row, "")
}

/// The session of a row whose session columns carry `prefix`, as a join aliases them.
pub(super) fn session_of_prefixed(row: &PgRow, prefix: &str) -> Result<Session, sqlx::Error> {
    let column = |name: &str| format!("{prefix}{name}");
    let created_at: OffsetDateTime = row.try_get(column("created_at").as_str())?;
    let expires_at: OffsetDateTime = row.try_get(column("expires_at").as_str())?;
    let revoked_at: Option<OffsetDateTime> = row.try_get(column("revoked_at").as_str())?;
    Ok(Session {
        id: row.try_get(column("id").as_str())?,
        user_id: row.try_get(column("user_id").as_str())?,
        ip_address: row.try_get(column("ip_address").as_str())?,
        user_agent: row.try_get(column("user_agent").as_str())?,
        created_at: SystemTime::from(created_at),
        expires_at: SystemTime::from(expires_at),
        revoked_at: revoked_at.map(SystemTime::from),
        revoked_reason: reason_of(row, &column("revoked_reason"))?,
        remember_me: row.try_get(column("remember_me").as_str())?,
    })
}

/// Logs the failure and answers the port error, which carries no detail.
pub(super) fn store_failed(error: &sqlx::Error) -> SessionStoreError {
    tracing::warn!(%error, "the session tables could not be read or written");
    SessionStoreError
}

#[async_trait]
impl SessionStore for PgSessionStore {
    async fn insert_session(&self, session: &Session) -> Result<(), SessionStoreError> {
        self.insert(session)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn find_session(
        &self,
        id: &str,
        now: SystemTime,
    ) -> Result<Option<Session>, SessionStoreError> {
        self.find(id, now)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn revoke_session(
        &self,
        id: &str,
        at: SystemTime,
        reason: RevocationReason,
    ) -> Result<bool, SessionStoreError> {
        self.revoke_one(id, at, reason)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn revoke_session_and_tokens(
        &self,
        id: &str,
        at: SystemTime,
        reason: RevocationReason,
    ) -> Result<(), SessionStoreError> {
        self.revoke_with_tokens(id, at, reason)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn revoke_by_user(
        &self,
        user_id: &str,
        except_session_id: Option<&str>,
        at: SystemTime,
        reason: RevocationReason,
    ) -> Result<RevokedCount, SessionStoreError> {
        self.revoke_for_user(user_id, except_session_id, at, reason)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn insert_refresh_token(&self, token: &RefreshToken) -> Result<(), SessionStoreError> {
        refresh_tokens::insert(&self.pool, token)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn find_refresh_token_with_session(
        &self,
        token_hash: &str,
        now: SystemTime,
    ) -> Result<Option<(RefreshToken, Session)>, SessionStoreError> {
        refresh_tokens::find_with_session(&self.pool, token_hash, now)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn rotate_refresh_token(
        &self,
        old_token_hash: &str,
        new_token: &RefreshToken,
        at: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        refresh_tokens::rotate(&self.pool, old_token_hash, new_token, at)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn find_refresh_token(
        &self,
        token_hash: &str,
        now: SystemTime,
    ) -> Result<Option<RefreshToken>, SessionStoreError> {
        refresh_tokens::find(&self.pool, token_hash, now)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn refresh_tokens_of_session(
        &self,
        session_id: &str,
    ) -> Result<Vec<RefreshToken>, SessionStoreError> {
        refresh_tokens::of_session(&self.pool, session_id)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn mark_rotated_if_active(
        &self,
        token_hash: &str,
        at: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        refresh_tokens::mark_rotated(&self.pool, token_hash, at)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn mark_grace_used_if_eligible(
        &self,
        token_hash: &str,
        window_started_at: SystemTime,
        now: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        refresh_tokens::mark_grace_used(&self.pool, token_hash, window_started_at, now)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn supersede_active(
        &self,
        session_id: &str,
        except_token_id: &str,
        at: SystemTime,
    ) -> Result<u64, SessionStoreError> {
        refresh_tokens::supersede(&self.pool, session_id, except_token_id, at)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn save_pending_two_factor(
        &self,
        pending: &PendingTwoFactor,
    ) -> Result<(), SessionStoreError> {
        pending_two_factor::save(&self.pool, pending)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn find_pending_two_factor(
        &self,
        id: &str,
        now: SystemTime,
    ) -> Result<Option<PendingTwoFactor>, SessionStoreError> {
        pending_two_factor::find(&self.pool, id, now)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn consume_pending_two_factor(
        &self,
        id: &str,
        now: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        pending_two_factor::consume(&self.pool, id, now)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn reserve_pending_attempt(
        &self,
        id: &str,
        now: SystemTime,
        max_attempts: u32,
    ) -> Result<Option<u32>, SessionStoreError> {
        pending_two_factor::reserve_attempt(&self.pool, id, now, max_attempts)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn delete_pending_two_factor(&self, id: &str) -> Result<bool, SessionStoreError> {
        pending_two_factor::delete(&self.pool, id)
            .await
            .map_err(|error| store_failed(&error))
    }
}

#[cfg(test)]
mod tests;
