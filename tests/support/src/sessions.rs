//! A session store that keeps sessions in memory, for the tests that authenticate requests.
//!
//! It stores and finds sessions with the expiry predicate of the real store and revokes them;
//! every other table of the port answers as an empty one.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use async_trait::async_trait;
use user_domain::session::{
    PendingTwoFactor, RefreshToken, RevocationReason, RevokedCount, Session, SessionStore,
    SessionStoreError,
};

/// Sessions in memory; it can be told to fail.
#[derive(Debug, Default)]
pub struct InMemorySessions {
    sessions: Mutex<Vec<Session>>,
    failing: bool,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl InMemorySessions {
    /// A store that holds `session`.
    #[must_use]
    pub fn with(self, session: Session) -> Self {
        locked(&self.sessions).push(session);
        self
    }

    /// A store whose every answer is an error.
    #[must_use]
    pub const fn failing(mut self) -> Self {
        self.failing = true;
        self
    }

    fn check(&self) -> Result<(), SessionStoreError> {
        if self.failing {
            Err(SessionStoreError)
        } else {
            Ok(())
        }
    }
}

#[async_trait]
impl SessionStore for InMemorySessions {
    async fn insert_session(&self, session: &Session) -> Result<(), SessionStoreError> {
        self.check()?;
        locked(&self.sessions).push(session.clone());
        Ok(())
    }

    async fn find_session(
        &self,
        id: &str,
        now: SystemTime,
    ) -> Result<Option<Session>, SessionStoreError> {
        self.check()?;
        Ok(locked(&self.sessions)
            .iter()
            .find(|session| session.id == id && session.expires_at >= now)
            .cloned())
    }

    async fn revoke_session(
        &self,
        id: &str,
        at: SystemTime,
        reason: RevocationReason,
    ) -> Result<bool, SessionStoreError> {
        self.check()?;
        Ok(locked(&self.sessions)
            .iter_mut()
            .find(|session| session.id == id && !session.is_revoked())
            .is_some_and(|session| {
                session.revoke(at, reason);
                true
            }))
    }

    async fn revoke_session_and_tokens(
        &self,
        id: &str,
        at: SystemTime,
        reason: RevocationReason,
    ) -> Result<(), SessionStoreError> {
        self.revoke_session(id, at, reason).await.map(|_revoked| ())
    }

    async fn revoke_by_user(
        &self,
        user_id: &str,
        except_session_id: Option<&str>,
        at: SystemTime,
        reason: RevocationReason,
    ) -> Result<RevokedCount, SessionStoreError> {
        self.check()?;
        let mut count = RevokedCount::default();
        for session in locked(&self.sessions).iter_mut().filter(|session| {
            session.user_id == user_id
                && !session.is_revoked()
                && except_session_id != Some(session.id.as_str())
        }) {
            session.revoke(at, reason);
            count.sessions = count.sessions.saturating_add(1);
        }
        Ok(count)
    }

    async fn insert_refresh_token(&self, _token: &RefreshToken) -> Result<(), SessionStoreError> {
        self.check()
    }

    async fn find_refresh_token(
        &self,
        _token_hash: &str,
        _now: SystemTime,
    ) -> Result<Option<RefreshToken>, SessionStoreError> {
        self.check().map(|()| None)
    }

    async fn refresh_tokens_of_session(
        &self,
        _session_id: &str,
    ) -> Result<Vec<RefreshToken>, SessionStoreError> {
        self.check().map(|()| Vec::new())
    }

    async fn mark_rotated_if_active(
        &self,
        _token_hash: &str,
        _at: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        self.check().map(|()| false)
    }

    async fn rotate_refresh_token(
        &self,
        _old_token_hash: &str,
        _new_token: &RefreshToken,
        _at: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        self.check().map(|()| false)
    }

    async fn mark_grace_used_if_eligible(
        &self,
        _token_hash: &str,
        _window_started_at: SystemTime,
        _now: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        self.check().map(|()| false)
    }

    async fn supersede_active(
        &self,
        _session_id: &str,
        _except_token_id: &str,
        _at: SystemTime,
    ) -> Result<u64, SessionStoreError> {
        self.check().map(|()| 0)
    }

    async fn save_pending_two_factor(
        &self,
        _pending: &PendingTwoFactor,
    ) -> Result<(), SessionStoreError> {
        self.check()
    }

    async fn find_pending_two_factor(
        &self,
        _id: &str,
        _now: SystemTime,
    ) -> Result<Option<PendingTwoFactor>, SessionStoreError> {
        self.check().map(|()| None)
    }

    async fn consume_pending_two_factor(
        &self,
        _id: &str,
        _now: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        self.check().map(|()| false)
    }

    async fn reserve_pending_attempt(
        &self,
        _id: &str,
        _now: SystemTime,
        _max_attempts: u32,
    ) -> Result<Option<u32>, SessionStoreError> {
        self.check().map(|()| None)
    }

    async fn release_pending_attempt(&self, _id: &str) -> Result<(), SessionStoreError> {
        self.check()
    }

    async fn delete_pending_two_factor(&self, _id: &str) -> Result<bool, SessionStoreError> {
        self.check().map(|()| false)
    }
}
