//! The `auth_sessions` table and the store that joins it with the refresh-token and the
//! pending-second-factor tables.
//!
//! The lock order is the same everywhere: the row of the user, then the rows of the sessions
//! ordered by id, then the rows of the tokens. A revocation of every session of a user takes the
//! user row `FOR UPDATE`, locks the sessions, and then runs one statement in which a data-modifying
//! common table expression revokes all the sessions and tokens of the user by `user_id`. The
//! opening of a session reads the user row `FOR SHARE` in its transaction, so that it is ordered
//! against a revocation: a session that commits first is revoked by it, one that comes after sees
//! the changed credentials and is refused, and none escapes. A rotation, a reuse in the grace window
//! and the revocation of one session start at the session row (they never wait for the user row
//! after they hold a session or a token), so no cycle is possible and a sign-out and a refresh of
//! one session cannot wait for each other (PostgreSQL error 40P01). A common table expression does
//! not order its parts, so each lock is a statement of its own.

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

/// The first lock of a revocation of every session of a user: the user row, first in the lock
/// order. The id is a text that may not be a UUID (an unknown user locks nothing).
const LOCK_USER: &str = "SELECT 1 FROM users WHERE id = CASE WHEN $1::varchar ~ \
    '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' THEN $1::varchar::uuid END \
    FOR UPDATE";

/// The password of the user, read `FOR SHARE` by the transaction that opens a session, so that a
/// change of the credentials (which updates the row and then revokes the sessions) is ordered
/// against it.
const READ_PASSWORD_FOR_SHARE: &str = "SELECT password FROM users WHERE id = CASE WHEN $1::varchar ~ \
    '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' THEN $1::varchar::uuid END \
    FOR SHARE";

/// [`READ_PASSWORD_FOR_SHARE`] with the state of the second factor, for the opening of a session.
const READ_SIGN_IN_FOR_SHARE: &str = "SELECT password, two_factor_enabled FROM users \
    WHERE id = CASE WHEN $1::varchar ~ \
    '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' THEN $1::varchar::uuid END \
    FOR SHARE";

/// Locks the row of the user `FOR SHARE` and answers whether the password and the state of the
/// second factor are still `expected`. A user that is gone is a change.
async fn sign_in_is_unchanged(
    connection: &mut PgConnection,
    user_id: &str,
    (password_hash, second_factor): (&str, bool),
) -> Result<bool, sqlx::Error> {
    let stored: Option<(String, bool)> = sqlx::query_as(READ_SIGN_IN_FOR_SHARE)
        .bind(user_id)
        .fetch_optional(connection)
        .await?;
    Ok(stored.is_some_and(|(hash, enabled)| hash == password_hash && enabled == second_factor))
}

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

/// Revokes the sessions of a user, but the spared one, and their tokens, all by `user_id`. Run it
/// after [`LOCK_USER`] and [`LOCK_SESSIONS_OF_USER`], on the same transaction: no session of the
/// user can be committed meanwhile, so none escapes.
const REVOKE_BY_USER: &str = "WITH revoked AS ( \
        UPDATE auth_sessions SET revoked_at = $3, revoked_reason = $4 \
        WHERE user_id = $1 AND revoked_at IS NULL AND ($2::varchar IS NULL OR id <> $2) \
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

    /// Stores the first token and the session of a sign-in, when the password and the state of the
    /// second factor are still the ones of the sign-in; the row of the user is read `FOR SHARE` for
    /// the whole transaction.
    async fn open_guarded(
        &self,
        session: &Session,
        token: &RefreshToken,
        expected: (&str, bool),
    ) -> Result<bool, sqlx::Error> {
        let mut work = UnitOfWork::begin(&self.pool).await?;
        if !sign_in_is_unchanged(work.connection(), &session.user_id, expected).await? {
            return Ok(false);
        }
        refresh_tokens::insert(work.connection(), token).await?;
        insert_session_on(work.connection(), session).await?;
        work.commit().await?;
        Ok(true)
    }

    async fn save_pending_guarded(
        &self,
        pending: &PendingTwoFactor,
        expected_password_hash: &str,
    ) -> Result<bool, sqlx::Error> {
        let mut work = UnitOfWork::begin(&self.pool).await?;
        if !password_is_unchanged(work.connection(), &pending.user_id, expected_password_hash)
            .await?
        {
            return Ok(false);
        }
        pending_two_factor::save(work.connection(), pending).await?;
        work.commit().await?;
        Ok(true)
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

/// Reads the password of the user `FOR SHARE` on `connection`, which is the connection of a
/// transaction, and answers whether it still equals `expected`. A user that is gone is a change.
pub(super) async fn password_is_unchanged(
    connection: &mut PgConnection,
    user_id: &str,
    expected: &str,
) -> Result<bool, sqlx::Error> {
    let stored: Option<String> = sqlx::query_scalar(READ_PASSWORD_FOR_SHARE)
        .bind(user_id)
        .fetch_optional(connection)
        .await?;
    Ok(stored.as_deref() == Some(expected))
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
/// The user row is locked first, then the sessions ordered by id, and then every session and token
/// of the user is revoked.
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
    sqlx::query(LOCK_USER)
        .bind(user_id)
        .execute(&mut *connection)
        .await?;
    sqlx::query(LOCK_SESSIONS_OF_USER)
        .bind(user_id)
        .bind(except_session_id)
        .execute(&mut *connection)
        .await?;
    let row = sqlx::query(REVOKE_BY_USER)
        .bind(user_id)
        .bind(except_session_id)
        .bind(OffsetDateTime::from(at))
        .bind(reason.as_str())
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

    async fn reuse_refresh_token_in_grace(
        &self,
        token_hash: &str,
        window_started_at: SystemTime,
        successor: &RefreshToken,
        now: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        refresh_tokens::reuse_in_grace(&self.pool, token_hash, window_started_at, successor, now)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn open_session(
        &self,
        session: &Session,
        refresh_token: &RefreshToken,
        expected_password_hash: &str,
        second_factor: bool,
    ) -> Result<bool, SessionStoreError> {
        self.open_guarded(
            session,
            refresh_token,
            (expected_password_hash, second_factor),
        )
        .await
        .map_err(|error| store_failed(&error))
    }

    async fn save_pending_two_factor_if_password(
        &self,
        pending: &PendingTwoFactor,
        expected_password_hash: &str,
    ) -> Result<bool, SessionStoreError> {
        self.save_pending_guarded(pending, expected_password_hash)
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

    async fn release_pending_attempt(&self, id: &str) -> Result<(), SessionStoreError> {
        pending_two_factor::release_attempt(&self.pool, id)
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
