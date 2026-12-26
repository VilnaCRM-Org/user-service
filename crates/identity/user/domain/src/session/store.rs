//! The port of the session, refresh-token and pending-second-factor tables.
//!
//! Every method that decides a race is one conditional write: PostgreSQL's row lock serialises two
//! writers and the loser sees "nothing changed". A read that takes `now` applies the expiry
//! predicate itself, so a row that the reaper has not removed yet is never returned.

use std::time::SystemTime;

use shared_domain::{Classified, ErrorClass};

use super::auth_session::Session;
use super::pending_two_factor::PendingTwoFactor;
use super::refresh_token::RefreshToken;
use super::revocation::RevocationReason;

/// The store could not answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the session store is unavailable")]
pub struct SessionStoreError;

impl Classified for SessionStoreError {
    fn class(&self) -> ErrorClass {
        ErrorClass::Transient
    }
}

/// How many rows a revocation by user changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RevokedCount {
    /// Sessions that were active and are revoked now.
    pub sessions: u64,
    /// Refresh tokens that were active and are revoked now.
    pub refresh_tokens: u64,
}

/// Stores sessions, refresh tokens and pending second-factor steps.
#[async_trait::async_trait]
pub trait SessionStore: std::fmt::Debug + Send + Sync {
    /// Stores a new session.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn insert_session(&self, session: &Session) -> Result<(), SessionStoreError>;

    /// The session `id`, unless it ended before `now`. A revoked session is returned.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn find_session(
        &self,
        id: &str,
        now: SystemTime,
    ) -> Result<Option<Session>, SessionStoreError>;

    /// Revokes the session `id` unless it is revoked already; answers whether this call revoked it.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn revoke_session(
        &self,
        id: &str,
        at: SystemTime,
        reason: RevocationReason,
    ) -> Result<bool, SessionStoreError>;

    /// Revokes the session `id` and every active refresh token of it, in one transaction under the
    /// lock of the session row.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn revoke_session_and_tokens(
        &self,
        id: &str,
        at: SystemTime,
        reason: RevocationReason,
    ) -> Result<(), SessionStoreError>;

    /// Revokes every active session of `user_id`, except `except_session_id`, and every active
    /// refresh token of those sessions and of the user, recording `reason`, in one transaction that
    /// locks the user row, then the sessions, before it revokes (no session of the user can be
    /// opened meanwhile, see [`Self::open_session`]).
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn revoke_by_user(
        &self,
        user_id: &str,
        except_session_id: Option<&str>,
        at: SystemTime,
        reason: RevocationReason,
    ) -> Result<RevokedCount, SessionStoreError>;

    /// Stores a new refresh token.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn insert_refresh_token(&self, token: &RefreshToken) -> Result<(), SessionStoreError>;

    /// The refresh token whose secret has the SHA-256 `token_hash`, unless it ended before `now`.
    /// A rotated or revoked token is returned.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn find_refresh_token(
        &self,
        token_hash: &str,
        now: SystemTime,
    ) -> Result<Option<RefreshToken>, SessionStoreError>;

    /// The refresh token whose secret has the SHA-256 `token_hash`, unless it ended before `now`,
    /// together with its session, unless that ended before `now` too; `None` when either is
    /// missing. A rotated, revoked or revoked-session pair is returned: the caller judges it.
    ///
    /// The provided body reads the two rows one after the other; a store may answer in one
    /// round trip.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn find_refresh_token_with_session(
        &self,
        token_hash: &str,
        now: SystemTime,
    ) -> Result<Option<(RefreshToken, Session)>, SessionStoreError> {
        let Some(token) = self.find_refresh_token(token_hash, now).await? else {
            return Ok(None);
        };
        let session = self.find_session(&token.session_id, now).await?;
        Ok(session.map(|session| (token, session)))
    }

    /// Rotates the token `old_token_hash` as [`Self::mark_rotated_if_active`] does and, only if this
    /// call won, stores `new_token` and supersedes every other active token of its session as
    /// [`Self::supersede_active`] does; answers whether this call won. Of several parallel calls for
    /// one token exactly one answers `true` and stores a token.
    ///
    /// The three writes are all-or-nothing: a store must implement them atomically (one statement
    /// or one transaction), so that a failure after the old token was marked never leaves the
    /// session without a successor. There is no provided body for that reason.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn rotate_refresh_token(
        &self,
        old_token_hash: &str,
        new_token: &RefreshToken,
        at: SystemTime,
    ) -> Result<bool, SessionStoreError>;

    /// Every refresh token of the session, whatever its state.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn refresh_tokens_of_session(
        &self,
        session_id: &str,
    ) -> Result<Vec<RefreshToken>, SessionStoreError>;

    /// Marks the token rotated if it is neither rotated, revoked nor expired; answers whether this
    /// call won. Of several parallel calls for one token exactly one answers `true`.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn mark_rotated_if_active(
        &self,
        token_hash: &str,
        at: SystemTime,
    ) -> Result<bool, SessionStoreError>;

    /// Spends the one reuse of a rotated token if it was rotated at or after `window_started_at`,
    /// has not spent it, is not revoked and has not ended before `now`; answers whether this call
    /// won.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn mark_grace_used_if_eligible(
        &self,
        token_hash: &str,
        window_started_at: SystemTime,
        now: SystemTime,
    ) -> Result<bool, SessionStoreError>;

    /// Marks every active token of the session except `except_token_id` as rotated and grace-used,
    /// so that any later use of it is theft; answers how many tokens it superseded.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn supersede_active(
        &self,
        session_id: &str,
        except_token_id: &str,
        at: SystemTime,
    ) -> Result<u64, SessionStoreError>;

    /// The reuse of a rotated token inside its grace window, in one step: spends the reuse as
    /// [`Self::mark_grace_used_if_eligible`] does and, only if this call won, stores `successor` and
    /// supersedes every other active token of its session as [`Self::supersede_active`] does;
    /// answers whether this call won.
    ///
    /// A store with transactions must run the three writes in one transaction, under the lock of
    /// the session row that a rotation and a revocation take first, so that a reuse neither
    /// deadlocks with them nor leaves an active token on a revoked session. The provided body runs
    /// them one after the other, which is right for a store without concurrency.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn reuse_refresh_token_in_grace(
        &self,
        token_hash: &str,
        window_started_at: SystemTime,
        successor: &RefreshToken,
        now: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        if !self
            .mark_grace_used_if_eligible(token_hash, window_started_at, now)
            .await?
        {
            return Ok(false);
        }
        self.insert_refresh_token(successor).await?;
        self.supersede_active(&successor.session_id, &successor.id, now)
            .await?;
        Ok(true)
    }

    /// Stores a first refresh token and its session, but only while the stored password hash of
    /// the user `session.user_id` still equals `expected_password_hash`, the hash that the caller
    /// verified, and the second factor of the user is still on or off as `second_factor` says;
    /// answers whether the rows were stored. A change of either makes the answer `false` and stores
    /// nothing.
    ///
    /// A store with transactions must read the hash `FOR SHARE` in the transaction of the two
    /// inserts, so that a change of the credentials and the revocation that follows it are ordered
    /// against this call: a session is either revoked by the change or refused. The provided body
    /// stores the rows without the check.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn open_session(
        &self,
        session: &Session,
        refresh_token: &RefreshToken,
        _expected_password_hash: &str,
        _second_factor: bool,
    ) -> Result<bool, SessionStoreError> {
        self.insert_refresh_token(refresh_token).await?;
        self.insert_session(session).await?;
        Ok(true)
    }

    /// Stores a pending step as [`Self::save_pending_two_factor`] does, but only while the stored
    /// password hash of its user still equals `expected_password_hash`; answers whether it was
    /// stored. The check of [`Self::open_session`] applies.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn save_pending_two_factor_if_password(
        &self,
        pending: &PendingTwoFactor,
        _expected_password_hash: &str,
    ) -> Result<bool, SessionStoreError> {
        self.save_pending_two_factor(pending).await?;
        Ok(true)
    }

    /// Stores a pending step, or replaces the stored step of the same identifier.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn save_pending_two_factor(
        &self,
        pending: &PendingTwoFactor,
    ) -> Result<(), SessionStoreError>;

    /// The pending step `id`, unless it ended before `now`.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn find_pending_two_factor(
        &self,
        id: &str,
        now: SystemTime,
    ) -> Result<Option<PendingTwoFactor>, SessionStoreError>;

    /// Removes the pending step if it has not ended before `now`; answers whether this call removed
    /// it. Of several parallel calls exactly one answers `true`.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn consume_pending_two_factor(
        &self,
        id: &str,
        now: SystemTime,
    ) -> Result<bool, SessionStoreError>;

    /// Reserves one attempt on a live step before its code is checked, and answers the count of
    /// attempts including this one. The check of the cap and the count are one atomic step, so of
    /// several parallel requests at most `max_attempts` get a reservation; `None` when the step
    /// is gone, ended before `now` or has no attempt left.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn reserve_pending_attempt(
        &self,
        id: &str,
        now: SystemTime,
        max_attempts: u32,
    ) -> Result<Option<u32>, SessionStoreError>;

    /// Gives back a reserved attempt whose code was never looked at, such as one that the hasher
    /// refused as busy, in one atomic step. A step that is gone stays gone.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn release_pending_attempt(&self, id: &str) -> Result<(), SessionStoreError>;

    /// Removes the pending step; answers whether a row was removed.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn delete_pending_two_factor(&self, id: &str) -> Result<bool, SessionStoreError>;
}

#[cfg(test)]
mod tests;
