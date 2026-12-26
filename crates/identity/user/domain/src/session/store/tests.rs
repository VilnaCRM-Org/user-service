use std::future::Future;
use std::pin::pin;
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};
use std::time::SystemTime;

use shared_domain::{Classified as _, ErrorClass};

use super::{RevokedCount, SessionStore, SessionStoreError};
use crate::session::auth_session::{ClientContext, Session};
use crate::session::pending_two_factor::PendingTwoFactor;
use crate::session::refresh_token::RefreshToken;
use crate::session::revocation::RevocationReason;

#[test]
fn an_unavailable_store_is_transient() {
    assert_eq!(SessionStoreError.class(), ErrorClass::Transient);
    assert_eq!(
        SessionStoreError.to_string(),
        "the session store is unavailable"
    );
}

#[test]
fn nothing_is_revoked_by_default() {
    assert_eq!(
        RevokedCount::default(),
        RevokedCount {
            sessions: 0,
            refresh_tokens: 0
        }
    );
}

const NOW: SystemTime = SystemTime::UNIX_EPOCH;

/// The future of the fake store is ready at once, so one poll is enough.
fn run<T>(future: impl Future<Output = T>) -> T {
    let poll = pin!(future).poll(&mut Context::from_waker(Waker::noop()));
    let ready = match poll {
        Poll::Ready(value) => Some(value),
        Poll::Pending => None,
    };
    ready.expect("the fake store never waits")
}

/// A store that keeps the provided bodies of the port and records the writes they make.
#[derive(Debug, Default)]
struct Recording {
    token: Option<RefreshToken>,
    session: Option<Session>,
    grace_left: bool,
    calls: Mutex<Vec<String>>,
}

impl Recording {
    fn record(&self, call: &str) {
        self.calls.lock().unwrap().push(call.to_owned());
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl SessionStore for Recording {
    async fn insert_session(&self, session: &Session) -> Result<(), SessionStoreError> {
        self.record(&format!("session {}", session.id));
        Ok(())
    }

    async fn find_session(
        &self,
        _id: &str,
        _now: SystemTime,
    ) -> Result<Option<Session>, SessionStoreError> {
        Ok(self.session.clone())
    }

    async fn revoke_session(
        &self,
        _id: &str,
        _at: SystemTime,
        _reason: RevocationReason,
    ) -> Result<bool, SessionStoreError> {
        Err(SessionStoreError)
    }

    async fn revoke_session_and_tokens(
        &self,
        _id: &str,
        _at: SystemTime,
        _reason: RevocationReason,
    ) -> Result<(), SessionStoreError> {
        Err(SessionStoreError)
    }

    async fn revoke_by_user(
        &self,
        _user_id: &str,
        _except_session_id: Option<&str>,
        _at: SystemTime,
        _reason: RevocationReason,
    ) -> Result<RevokedCount, SessionStoreError> {
        Err(SessionStoreError)
    }

    async fn insert_refresh_token(&self, token: &RefreshToken) -> Result<(), SessionStoreError> {
        self.record(&format!("token {}", token.id));
        Ok(())
    }

    async fn find_refresh_token(
        &self,
        _token_hash: &str,
        _now: SystemTime,
    ) -> Result<Option<RefreshToken>, SessionStoreError> {
        Ok(self.token.clone())
    }

    async fn rotate_refresh_token(
        &self,
        _old_token_hash: &str,
        _new_token: &RefreshToken,
        _at: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        Err(SessionStoreError)
    }

    async fn refresh_tokens_of_session(
        &self,
        _session_id: &str,
    ) -> Result<Vec<RefreshToken>, SessionStoreError> {
        Err(SessionStoreError)
    }

    async fn mark_rotated_if_active(
        &self,
        _token_hash: &str,
        _at: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        Err(SessionStoreError)
    }

    async fn mark_grace_used_if_eligible(
        &self,
        token_hash: &str,
        _window_started_at: SystemTime,
        _now: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        self.record(&format!("grace {token_hash}"));
        Ok(self.grace_left)
    }

    async fn supersede_active(
        &self,
        session_id: &str,
        except_token_id: &str,
        _at: SystemTime,
    ) -> Result<u64, SessionStoreError> {
        self.record(&format!("supersede {session_id} but {except_token_id}"));
        Ok(1)
    }

    async fn save_pending_two_factor(
        &self,
        pending: &PendingTwoFactor,
    ) -> Result<(), SessionStoreError> {
        self.record(&format!("pending {}", pending.id));
        Ok(())
    }

    async fn find_pending_two_factor(
        &self,
        _id: &str,
        _now: SystemTime,
    ) -> Result<Option<PendingTwoFactor>, SessionStoreError> {
        Err(SessionStoreError)
    }

    async fn consume_pending_two_factor(
        &self,
        _id: &str,
        _now: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        Err(SessionStoreError)
    }

    async fn reserve_pending_attempt(
        &self,
        _id: &str,
        _now: SystemTime,
        _max_attempts: u32,
    ) -> Result<Option<u32>, SessionStoreError> {
        Err(SessionStoreError)
    }

    async fn delete_pending_two_factor(&self, _id: &str) -> Result<bool, SessionStoreError> {
        Err(SessionStoreError)
    }
}

fn token() -> RefreshToken {
    RefreshToken::issue(
        "t1".to_owned(),
        "s1".to_owned(),
        "u1".to_owned(),
        "a".repeat(64),
        NOW,
    )
}

fn session() -> Session {
    let client = ClientContext {
        ip_address: "203.0.113.9".to_owned(),
        user_agent: "agent/1.0".to_owned(),
    };
    Session::open("s1".to_owned(), "u1".to_owned(), client, (NOW, NOW), false)
}

#[test]
fn a_token_is_found_with_its_session_only_when_both_are_there() {
    for (stored_token, stored_session, found) in [
        (Some(token()), Some(session()), Some((token(), session()))),
        (Some(token()), None, None),
        (None, Some(session()), None),
    ] {
        let store = Recording {
            token: stored_token,
            session: stored_session,
            ..Recording::default()
        };

        let pair = run(store.find_refresh_token_with_session("hash", NOW)).unwrap();

        assert_eq!(pair, found);
    }
}

#[test]
fn a_reuse_in_grace_writes_the_successor_only_when_it_is_won() {
    for (grace_left, calls) in [
        (true, vec!["grace hash", "token t1", "supersede s1 but t1"]),
        (false, vec!["grace hash"]),
    ] {
        let store = Recording {
            grace_left,
            ..Recording::default()
        };

        let won = run(store.reuse_refresh_token_in_grace("hash", NOW, &token(), NOW)).unwrap();

        assert_eq!(won, grace_left);
        assert_eq!(store.calls(), calls);
    }
}

#[test]
fn a_session_is_opened_with_its_first_token() {
    let store = Recording::default();

    let opened = run(store.open_session(&session(), &token(), "hash", false)).unwrap();

    assert!(opened);
    assert_eq!(store.calls(), ["token t1", "session s1"]);
}

#[test]
fn a_pending_step_is_saved_after_the_password_check() {
    let store = Recording::default();
    let pending = PendingTwoFactor::begin("p1".to_owned(), "u1".to_owned(), NOW);

    let saved = run(store.save_pending_two_factor_if_password(&pending, "hash")).unwrap();

    assert!(saved);
    assert_eq!(store.calls(), ["pending p1"]);
}
