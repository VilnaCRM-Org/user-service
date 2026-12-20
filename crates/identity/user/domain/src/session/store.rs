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

    /// Revokes the session `id` and every active refresh token of it, in one statement.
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
    /// refresh token of those sessions and of the user, recording `reason`, in one statement.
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
    /// The provided body runs the three writes one after the other; a store may run them as one
    /// statement.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn rotate_refresh_token(
        &self,
        old_token_hash: &str,
        new_token: &RefreshToken,
        at: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        if !self.mark_rotated_if_active(old_token_hash, at).await? {
            return Ok(false);
        }
        self.insert_refresh_token(new_token).await?;
        self.supersede_active(&new_token.session_id, &new_token.id, at)
            .await?;
        Ok(true)
    }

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

    /// Removes the pending step; answers whether a row was removed.
    ///
    /// # Errors
    ///
    /// [`SessionStoreError`] when the store fails.
    async fn delete_pending_two_factor(&self, id: &str) -> Result<bool, SessionStoreError>;
}

#[cfg(test)]
mod tests;
