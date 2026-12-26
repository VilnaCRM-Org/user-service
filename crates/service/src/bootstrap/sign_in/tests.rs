use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use shared_application::rate_limit::PendingSessions as _;
use shared_domain::Clock as _;
use shared_domain::port::kv::KeyValueStore;
use shared_infrastructure::persistence::connect_lazy;
use test_support::clock::FakeClock;
use test_support::kv::FakeKeyValueStore;
use user_domain::session::{
    ClientContext, PendingTwoFactor, RefreshToken, RevocationReason, RevokedCount, Session,
    SessionStore, SessionStoreError,
};

use super::{SignInPorts, StoredPendingSessions, lockout_policy};
use crate::cli::ServeArgs;
use crate::config::Config;

/// The ports over a pool that never connects: the address of the test configuration accepts none.
fn ports_over(config: &Config, store: Arc<dyn KeyValueStore>) -> SignInPorts {
    SignInPorts::new(connect_lazy(&config.database).unwrap(), store, config)
}

fn config() -> Config {
    let mut args = ServeArgs {
        app_env: Some("test".to_owned()),
        ..ServeArgs::default()
    };
    args.database.url = Some("postgres://app:unused@127.0.0.1:1/app".to_owned());
    Config::from_args(args).unwrap()
}

#[test]
fn the_policy_is_the_configured_numbers() {
    let mut config = config();
    config.auth.lockout_max_attempts = 7;
    config.auth.lockout_account_max_attempts = 70;
    config.auth.lockout_attempt_window = Duration::from_secs(61);
    config.auth.lockout_duration = Duration::from_secs(62);

    let policy = lockout_policy(&config);

    assert_eq!(policy.max_attempts, 7);
    assert_eq!(policy.account_max_attempts, 70);
    assert_eq!(policy.attempt_window, Duration::from_secs(61));
    assert_eq!(policy.lock_duration, Duration::from_secs(62));
}

#[tokio::test]
async fn the_lockout_of_the_ports_can_be_moved_to_another_store() {
    let config = config();
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    let first = Arc::new(FakeKeyValueStore::new(Arc::<FakeClock>::clone(&clock)));
    let second = Arc::new(FakeKeyValueStore::new(clock));
    let ports = ports_over(&config, Arc::<FakeKeyValueStore>::clone(&first))
        .with_lockout_store(Arc::<FakeKeyValueStore>::clone(&second), &config);

    ports
        .lockout
        .record_failure("a@b.co", "203.0.113.7")
        .await
        .unwrap();

    assert!(
        first
            .get_now(&user_infrastructure::lockout::attempts_key("a@b.co"))
            .unwrap()
            .is_none()
    );
    assert!(
        second
            .get_now(&user_infrastructure::lockout::attempts_key("a@b.co"))
            .unwrap()
            .is_some()
    );
}

/// A session store that knows one pending step, or fails.
#[derive(Debug)]
struct Steps {
    known: Option<PendingTwoFactor>,
    failing: bool,
}

#[async_trait]
impl SessionStore for Steps {
    async fn find_pending_two_factor(
        &self,
        id: &str,
        now: SystemTime,
    ) -> Result<Option<PendingTwoFactor>, SessionStoreError> {
        if self.failing {
            return Err(SessionStoreError);
        }
        Ok(self
            .known
            .clone()
            .filter(|step| step.id == id && !step.is_expired(now)))
    }

    async fn insert_session(&self, _session: &Session) -> Result<(), SessionStoreError> {
        Ok(())
    }

    async fn find_session(
        &self,
        _id: &str,
        _now: SystemTime,
    ) -> Result<Option<Session>, SessionStoreError> {
        Ok(None)
    }

    async fn revoke_session(
        &self,
        _id: &str,
        _at: SystemTime,
        _reason: RevocationReason,
    ) -> Result<bool, SessionStoreError> {
        Ok(false)
    }

    async fn revoke_session_and_tokens(
        &self,
        _id: &str,
        _at: SystemTime,
        _reason: RevocationReason,
    ) -> Result<(), SessionStoreError> {
        Ok(())
    }

    async fn revoke_by_user(
        &self,
        _user_id: &str,
        _except_session_id: Option<&str>,
        _at: SystemTime,
        _reason: RevocationReason,
    ) -> Result<RevokedCount, SessionStoreError> {
        Ok(RevokedCount::default())
    }

    async fn insert_refresh_token(&self, _token: &RefreshToken) -> Result<(), SessionStoreError> {
        Ok(())
    }

    async fn find_refresh_token(
        &self,
        _token_hash: &str,
        _now: SystemTime,
    ) -> Result<Option<RefreshToken>, SessionStoreError> {
        Ok(None)
    }

    async fn refresh_tokens_of_session(
        &self,
        _session_id: &str,
    ) -> Result<Vec<RefreshToken>, SessionStoreError> {
        Ok(Vec::new())
    }

    async fn mark_rotated_if_active(
        &self,
        _token_hash: &str,
        _at: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        Ok(false)
    }

    async fn rotate_refresh_token(
        &self,
        _old_token_hash: &str,
        _new_token: &RefreshToken,
        _at: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        Ok(false)
    }

    async fn mark_grace_used_if_eligible(
        &self,
        _token_hash: &str,
        _window_started_at: SystemTime,
        _now: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        Ok(false)
    }

    async fn supersede_active(
        &self,
        _session_id: &str,
        _except_token_id: &str,
        _at: SystemTime,
    ) -> Result<u64, SessionStoreError> {
        Ok(0)
    }

    async fn save_pending_two_factor(
        &self,
        _pending: &PendingTwoFactor,
    ) -> Result<(), SessionStoreError> {
        Ok(())
    }

    async fn consume_pending_two_factor(
        &self,
        _id: &str,
        _now: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        Ok(false)
    }

    async fn reserve_pending_attempt(
        &self,
        _id: &str,
        _now: SystemTime,
        _max_attempts: u32,
    ) -> Result<Option<u32>, SessionStoreError> {
        Ok(None)
    }

    async fn release_pending_attempt(&self, _id: &str) -> Result<(), SessionStoreError> {
        Ok(())
    }

    async fn delete_pending_two_factor(&self, _id: &str) -> Result<bool, SessionStoreError> {
        Ok(false)
    }
}

fn lookup(steps: Steps, clock: &Arc<FakeClock>) -> StoredPendingSessions {
    StoredPendingSessions::new(Arc::new(steps), Arc::<FakeClock>::clone(clock))
}

fn step(clock: &FakeClock) -> PendingTwoFactor {
    PendingTwoFactor::begin("p1".to_owned(), "u1".to_owned(), clock.now())
}

#[tokio::test]
async fn a_live_pending_session_names_its_user() {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    let pending = lookup(
        Steps {
            known: Some(step(&clock)),
            failing: false,
        },
        &clock,
    );

    assert_eq!(pending.user_of("p1").await.as_deref(), Some("u1"));
    assert_eq!(pending.user_of("other").await, None);
}

#[tokio::test]
async fn an_ended_pending_session_names_nobody() {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    let pending = lookup(
        Steps {
            known: Some(step(&clock)),
            failing: false,
        },
        &clock,
    );
    clock.advance_minutes(10);

    assert_eq!(pending.user_of("p1").await, None);
}

#[tokio::test]
async fn a_failing_store_names_nobody() {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    let pending = lookup(
        Steps {
            known: None,
            failing: true,
        },
        &clock,
    );

    assert_eq!(pending.user_of("p1").await, None);
}

#[tokio::test]
async fn the_store_double_answers_empty_to_the_rest() {
    let store = Steps {
        known: None,
        failing: false,
    };
    let now = SystemTime::UNIX_EPOCH;
    let reason = RevocationReason::UserInitiated;

    let session = Session::open(
        "s".to_owned(),
        "u".to_owned(),
        ClientContext {
            ip_address: String::new(),
            user_agent: String::new(),
        },
        (now, now),
        false,
    );
    store.insert_session(&session).await.unwrap();
    let token = RefreshToken::issue(
        "t".to_owned(),
        "s".to_owned(),
        "u".to_owned(),
        "h".to_owned(),
        now,
    );
    store.insert_refresh_token(&token).await.unwrap();
    store
        .save_pending_two_factor(&PendingTwoFactor::begin(
            "p".to_owned(),
            "u".to_owned(),
            now,
        ))
        .await
        .unwrap();
    assert!(store.find_session("s", now).await.unwrap().is_none());
    assert!(!store.revoke_session("s", now, reason).await.unwrap());
    store
        .revoke_session_and_tokens("s", now, reason)
        .await
        .unwrap();
    assert_eq!(
        store
            .revoke_by_user("u", None, now, reason)
            .await
            .unwrap()
            .sessions,
        0
    );
    assert!(store.find_refresh_token("h", now).await.unwrap().is_none());
    assert_eq!(store.refresh_tokens_of_session("s").await.unwrap().len(), 0);
    assert!(!store.mark_rotated_if_active("h", now).await.unwrap());
    assert!(!store.rotate_refresh_token("h", &token, now).await.unwrap());
    assert!(
        !store
            .mark_grace_used_if_eligible("h", now, now)
            .await
            .unwrap()
    );
    assert_eq!(store.supersede_active("s", "t", now).await.unwrap(), 0);
    assert!(!store.consume_pending_two_factor("p", now).await.unwrap());
    assert!(
        store
            .reserve_pending_attempt("p", now, 5)
            .await
            .unwrap()
            .is_none()
    );
    assert!(!store.delete_pending_two_factor("p").await.unwrap());
}

fn kv() -> Arc<FakeKeyValueStore> {
    Arc::new(FakeKeyValueStore::new(Arc::new(FakeClock::at(
        SystemTime::UNIX_EPOCH,
    ))))
}

#[tokio::test]
async fn the_timing_floor_is_the_configured_milliseconds_and_zero_switches_it_off() {
    let mut config = config();
    config.auth.password_legacy_timing_floor = Duration::from_millis(1_500);
    let ports = ports_over(&config, kv());

    assert_eq!(ports.timing_floor, Some(Duration::from_millis(1_500)));

    config.auth.password_legacy_timing_floor = Duration::ZERO;
    let off = ports_over(&config, kv());
    assert_eq!(off.timing_floor, None);
}
