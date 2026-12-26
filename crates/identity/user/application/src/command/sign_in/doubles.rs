//! Doubles of the ports of the sign-in, and a handler assembled from them.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use shared_domain::{AuditEvent, AuditLog, Clock as _, Counter, Gauge, Histogram, Label, Metrics};
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::{InMemoryUsers, record};
use user_domain::access_token::{AccessTokenIssuer, IssueFailed};
use user_domain::credential::{HashingFailed, PasswordHasher, TokenGenerator, TokenHash};
use user_domain::lockout::{LockoutPolicy, LockoutStore, LockoutStoreError};
use user_domain::session::{
    PendingTwoFactor, RefreshToken, RevocationReason, RevokedCount, Session, SessionStore,
    SessionStoreError,
};
use user_domain::user::UserRecord;

use super::{CredentialPorts, Delay, SessionPorts, SessionSettings, SignInHandler, SignInRequest};

/// The password of every user of the tests.
pub(crate) const PASSWORD: &str = "Passw0rd!";
/// The identifier of the user of the tests.
pub(crate) const USER_ID: &str = "018dd6ba-e901-7a8c-b27d-65d122caca6b";
/// The address of the user of the tests.
pub(crate) const EMAIL: &str = "user@example.com";

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Hashes to `plain:<password>`; a hash that starts with `legacy:` needs a rehash.
/// The hash that [`PlainHasher`] cannot verify, so that a test sees which hash was checked.
pub(crate) const UNVERIFIABLE_HASH: &str = "unverifiable";

#[derive(Debug)]
pub(crate) struct PlainHasher {
    pub(crate) failing: bool,
}

#[async_trait]
impl PasswordHasher for PlainHasher {
    async fn hash(&self, plain_password: &str) -> Result<String, HashingFailed> {
        self.answer(format!("plain:{plain_password}"))
    }

    async fn verify(&self, hash: &str, plain_password: &str) -> Result<bool, HashingFailed> {
        if hash == UNVERIFIABLE_HASH {
            return self.answer(()).and_then(|()| {
                Err(HashingFailed {
                    reason: "unverifiable hash".to_owned(),
                })
            });
        }
        self.answer(
            hash == format!("plain:{plain_password}") || hash == format!("legacy:{plain_password}"),
        )
    }

    fn needs_rehash(&self, hash: &str) -> bool {
        hash.starts_with("legacy:")
    }
}

impl PlainHasher {
    fn answer<T>(&self, value: T) -> Result<T, HashingFailed> {
        if self.failing {
            Err(HashingFailed {
                reason: "double".to_owned(),
            })
        } else {
            Ok(value)
        }
    }
}

/// Remembers every hash that was checked, and answers as [`PlainHasher`] does.
#[derive(Debug, Default)]
pub(crate) struct RecordingHasher {
    checked: Mutex<Vec<String>>,
}

impl RecordingHasher {
    /// The hashes that were checked, in order.
    pub(crate) fn checked(&self) -> Vec<String> {
        locked(&self.checked).clone()
    }
}

#[async_trait]
impl PasswordHasher for RecordingHasher {
    async fn hash(&self, plain_password: &str) -> Result<String, HashingFailed> {
        PlainHasher { failing: false }.hash(plain_password).await
    }

    async fn verify(&self, hash: &str, plain_password: &str) -> Result<bool, HashingFailed> {
        locked(&self.checked).push(hash.to_owned());
        PlainHasher { failing: false }
            .verify(hash, plain_password)
            .await
    }

    fn needs_rehash(&self, hash: &str) -> bool {
        PlainHasher { failing: false }.needs_rehash(hash)
    }
}

/// A lockout that locks after `limit` failures and can fail.
#[derive(Debug)]
pub(crate) struct CountingLockout {
    pub(crate) limit: u32,
    pub(crate) failures: Mutex<u32>,
    pub(crate) failing: bool,
    /// The read of `is_locked` (1-based) from which the account counts as locked, as when a
    /// parallel request locks it meanwhile.
    pub(crate) locked_from_read: Option<u32>,
    pub(crate) reads: Mutex<u32>,
    /// The read of `is_locked` (1-based) from which the store cannot answer.
    pub(crate) fail_from_read: Option<u32>,
    /// The client address of every call, in order.
    pub(crate) clients: Mutex<Vec<String>>,
    /// How much longer a lock stands; the store cannot say without one.
    pub(crate) remaining: Option<Duration>,
}

impl CountingLockout {
    pub(crate) fn new(limit: u32) -> Self {
        Self {
            limit,
            failures: Mutex::new(0),
            failing: false,
            locked_from_read: None,
            remaining: Some(LockoutPolicy::default().lock_duration),
            reads: Mutex::new(0),
            fail_from_read: None,
            clients: Mutex::new(Vec::new()),
        }
    }

    fn check(&self) -> Result<(), LockoutStoreError> {
        if self.failing {
            Err(LockoutStoreError {
                retry_after: Duration::from_secs(5),
            })
        } else {
            Ok(())
        }
    }

    pub(crate) fn count(&self) -> u32 {
        *locked(&self.failures)
    }

    fn seen(&self, client: &str) {
        locked(&self.clients).push(client.to_owned());
    }

    /// The client address of every call, in order.
    pub(crate) fn clients(&self) -> Vec<String> {
        locked(&self.clients).clone()
    }
}

#[async_trait]
impl LockoutStore for CountingLockout {
    fn policy(&self) -> LockoutPolicy {
        LockoutPolicy::default()
    }

    async fn is_locked(&self, _email: &str, client: &str) -> Result<bool, LockoutStoreError> {
        self.check()?;
        self.seen(client);
        let read = {
            let mut reads = locked(&self.reads);
            *reads = reads.saturating_add(1);
            *reads
        };
        if self.fail_from_read.is_some_and(|from| read >= from) {
            return Err(LockoutStoreError {
                retry_after: Duration::from_secs(5),
            });
        }
        let raced = self.locked_from_read.is_some_and(|from| read >= from);
        Ok(raced || *locked(&self.failures) >= self.limit)
    }

    async fn lock_remaining(
        &self,
        _email: &str,
        _client: &str,
    ) -> Result<Duration, LockoutStoreError> {
        self.check()?;
        self.remaining.ok_or(LockoutStoreError {
            retry_after: Duration::from_secs(5),
        })
    }

    async fn record_failure(&self, _email: &str, client: &str) -> Result<bool, LockoutStoreError> {
        self.check()?;
        self.seen(client);
        let mut failures = locked(&self.failures);
        *failures = failures.saturating_add(1);
        Ok(*failures >= self.limit)
    }

    async fn clear(&self, _email: &str, client: &str) -> Result<(), LockoutStoreError> {
        self.check()?;
        self.seen(client);
        *locked(&self.failures) = 0;
        Ok(())
    }

    async fn clear_account(&self, _email: &str) -> Result<(), LockoutStoreError> {
        self.check()?;
        *locked(&self.failures) = 0;
        Ok(())
    }
}

/// Hands out `token-<length>` and digests to `digest:<token>`.
#[derive(Debug)]
pub(crate) struct FixedTokens;

impl TokenGenerator for FixedTokens {
    fn generate(&self, byte_length: usize) -> String {
        format!("token-{byte_length}")
    }

    fn generate_url_safe(&self, byte_length: usize) -> String {
        self.generate(byte_length)
    }
}

impl TokenHash for FixedTokens {
    fn digest(&self, token: &str) -> String {
        format!("digest:{token}")
    }

    fn matches(&self, candidate: &str, stored_hash: &str) -> bool {
        self.digest(candidate) == stored_hash
    }
}

/// Signs `jwt:<subject>:<session>`, or fails.
#[derive(Debug)]
pub(crate) struct FixedIssuer {
    pub(crate) failing: bool,
}

impl AccessTokenIssuer for FixedIssuer {
    fn issue(&self, subject: &str, session_id: &str) -> Result<String, IssueFailed> {
        if self.failing {
            Err(IssueFailed)
        } else {
            Ok(format!("jwt:{subject}:{session_id}"))
        }
    }

    fn issue_service(
        &self,
        client_id: &str,
        token_id: &str,
        _scopes: &[&str],
        _lifetime: Duration,
    ) -> Result<String, IssueFailed> {
        Ok(format!("service:{client_id}:{token_id}"))
    }
}

/// Remembers the events.
#[derive(Debug, Default)]
pub(crate) struct RecordedAudit(Mutex<Vec<AuditEvent>>);

impl RecordedAudit {
    pub(crate) fn events(&self) -> Vec<AuditEvent> {
        locked(&self.0).clone()
    }
}

impl AuditLog for RecordedAudit {
    fn record(&self, event: &AuditEvent) {
        locked(&self.0).push(event.clone());
    }
}

/// Keeps what a sign-in writes and answers empty to the rest.
#[derive(Debug, Default)]
pub(crate) struct MemorySessions {
    pub(crate) sessions: Mutex<Vec<Session>>,
    pub(crate) tokens: Mutex<Vec<RefreshToken>>,
    pub(crate) pending: Mutex<Vec<PendingTwoFactor>>,
    pub(crate) failing: Option<Failing>,
}

/// What a [`MemorySessions`] refuses to store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Failing {
    Sessions,
    Tokens,
    Pending,
    /// The password changed after it was verified: nothing is stored, and the store says so.
    PasswordChanged,
}

impl MemorySessions {
    fn refuse(&self, operation: Failing) -> Result<(), SessionStoreError> {
        if self.failing == Some(operation) {
            Err(SessionStoreError)
        } else {
            Ok(())
        }
    }
}

#[async_trait]
impl SessionStore for MemorySessions {
    async fn insert_session(&self, session: &Session) -> Result<(), SessionStoreError> {
        self.refuse(Failing::Sessions)?;
        locked(&self.sessions).push(session.clone());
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

    async fn open_session(
        &self,
        session: &Session,
        refresh_token: &RefreshToken,
        _expected_password_hash: &str,
        _second_factor: bool,
    ) -> Result<bool, SessionStoreError> {
        if self.failing == Some(Failing::PasswordChanged) {
            return Ok(false);
        }
        self.insert_refresh_token(refresh_token).await?;
        self.insert_session(session).await?;
        Ok(true)
    }

    async fn save_pending_two_factor_if_password(
        &self,
        pending: &PendingTwoFactor,
        _expected_password_hash: &str,
    ) -> Result<bool, SessionStoreError> {
        if self.failing == Some(Failing::PasswordChanged) {
            return Ok(false);
        }
        self.save_pending_two_factor(pending).await?;
        Ok(true)
    }

    async fn insert_refresh_token(&self, token: &RefreshToken) -> Result<(), SessionStoreError> {
        self.refuse(Failing::Tokens)?;
        locked(&self.tokens).push(token.clone());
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
        pending: &PendingTwoFactor,
    ) -> Result<(), SessionStoreError> {
        self.refuse(Failing::Pending)?;
        locked(&self.pending).push(pending.clone());
        Ok(())
    }

    async fn find_pending_two_factor(
        &self,
        _id: &str,
        _now: SystemTime,
    ) -> Result<Option<PendingTwoFactor>, SessionStoreError> {
        Ok(None)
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

/// The settings of the tests: the production values.
pub(crate) const SETTINGS: SessionSettings = SessionSettings {
    standard_session_ttl: Duration::from_mins(15),
    remember_me_session_ttl: Duration::from_hours(720),
    refresh_token_lifetime: Duration::from_hours(720),
    pending_two_factor_ttl: Duration::from_secs(300),
};

/// A user with [`PASSWORD`], confirmed, with two-factor authentication when `two_factor`.
pub(crate) fn user(two_factor: bool, hash: &str) -> UserRecord {
    UserRecord {
        password_hash: hash.to_owned(),
        two_factor_enabled: two_factor,
        ..record(USER_ID, EMAIL)
    }
}

/// A sign-in request of the user of the tests with `password`.
pub(crate) fn request(email: &str, password: &str, remember_me: bool) -> SignInRequest {
    SignInRequest {
        email: email.to_owned(),
        password: password.to_owned(),
        remember_me,
        client: user_domain::session::ClientContext {
            ip_address: "203.0.113.7".to_owned(),
            user_agent: "tests".to_owned(),
        },
    }
}

/// A delay whose second reading of the clock is `spent` after the first, and that remembers the
/// waits it was asked for without waiting.
#[derive(Debug)]
pub(crate) struct FakeDelay {
    base: tokio::time::Instant,
    spent: Duration,
    readings: Mutex<u32>,
    slept: Mutex<Vec<Duration>>,
}

impl FakeDelay {
    pub(crate) fn new(spent: Duration) -> Self {
        Self {
            base: tokio::time::Instant::now(),
            spent,
            readings: Mutex::new(0),
            slept: Mutex::new(Vec::new()),
        }
    }

    /// The waits that were asked for, in order.
    pub(crate) fn slept(&self) -> Vec<Duration> {
        locked(&self.slept).clone()
    }
}

#[async_trait]
impl Delay for FakeDelay {
    fn now(&self) -> tokio::time::Instant {
        let mut readings = locked(&self.readings);
        *readings = readings.saturating_add(1);
        if *readings == 1 {
            self.base
        } else {
            self.base.checked_add(self.spent).unwrap()
        }
    }

    async fn sleep(&self, duration: Duration) {
        locked(&self.slept).push(duration);
    }
}

/// Counts what is incremented, by counter.
#[derive(Debug, Default)]
pub(crate) struct CountedMetrics {
    counters: Mutex<Vec<Counter>>,
}

impl CountedMetrics {
    /// How many times `counter` was incremented.
    pub(crate) fn count(&self, counter: Counter) -> usize {
        locked(&self.counters)
            .iter()
            .filter(|seen| **seen == counter)
            .count()
    }
}

impl Metrics for CountedMetrics {
    fn increment(&self, counter: Counter, _labels: &[(Label, &str)]) {
        locked(&self.counters).push(counter);
    }

    fn set(&self, _gauge: Gauge, _value: f64) {}

    fn observe(&self, _histogram: Histogram, _labels: &[(Label, &str)], _value: f64) {}
}

/// Everything a test looks at after a sign-in.
pub(crate) struct Rig {
    pub(crate) handler: SignInHandler,
    pub(crate) sessions: Arc<MemorySessions>,
    pub(crate) lockout: Arc<CountingLockout>,
    pub(crate) audit: Arc<RecordedAudit>,
    pub(crate) users: Arc<InMemoryUsers>,
    pub(crate) clock: Arc<FakeClock>,
    pub(crate) metrics: Arc<CountedMetrics>,
    pub(crate) delay: Arc<FakeDelay>,
}

/// The parts of a rig that a test replaces.
pub(crate) struct Parts {
    pub(crate) users: InMemoryUsers,
    pub(crate) sessions: MemorySessions,
    pub(crate) lockout: CountingLockout,
    pub(crate) hasher: PlainHasher,
    pub(crate) issuer: FixedIssuer,
    /// The hash that an address without an account is checked against.
    pub(crate) dummy_hash: String,
    /// The timing floor of a refused sign-in, when there is one.
    pub(crate) timing_floor: Option<Duration>,
    /// How long the hashing of a refusal is taken to last, as the fake delay tells it.
    pub(crate) spent: Duration,
    /// A hasher that stands in for `hasher`, which a test uses to see what is checked.
    pub(crate) passwords: Option<Arc<dyn PasswordHasher>>,
}

impl Default for Parts {
    fn default() -> Self {
        Self {
            users: InMemoryUsers::new().with(user(false, &format!("plain:{PASSWORD}"))),
            sessions: MemorySessions::default(),
            lockout: CountingLockout::new(3),
            hasher: PlainHasher { failing: false },
            issuer: FixedIssuer { failing: false },
            dummy_hash: "plain:user-auth-dummy-password".to_owned(),
            timing_floor: None,
            spent: Duration::ZERO,
            passwords: None,
        }
    }
}

impl Parts {
    /// The rig over these parts.
    pub(crate) fn rig(self) -> Rig {
        let sessions = Arc::new(self.sessions);
        let lockout = Arc::new(self.lockout);
        let audit = Arc::new(RecordedAudit::default());
        let users = Arc::new(self.users);
        let clock = Arc::new(FakeClock::at(
            SystemTime::UNIX_EPOCH
                .checked_add(Duration::from_secs(1_000))
                .unwrap(),
        ));
        let metrics = Arc::new(CountedMetrics::default());
        let delay = Arc::new(FakeDelay::new(self.spent));
        let handler = SignInHandler::new(
            CredentialPorts {
                users: Arc::<InMemoryUsers>::clone(&users),
                passwords: self.passwords.unwrap_or_else(|| Arc::new(self.hasher)),
                lockout: Arc::<CountingLockout>::clone(&lockout),
                dummy_hash: self.dummy_hash,
                timing_floor: self.timing_floor,
                delay: Arc::<FakeDelay>::clone(&delay),
            },
            SessionPorts {
                sessions: Arc::<MemorySessions>::clone(&sessions),
                access_tokens: Arc::new(self.issuer),
                tokens: Arc::new(FixedTokens),
                hashes: Arc::new(FixedTokens),
                clock: Arc::<FakeClock>::clone(&clock),
                ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
            },
            SETTINGS,
            Arc::<RecordedAudit>::clone(&audit),
        )
        .with_metrics(Arc::<CountedMetrics>::clone(&metrics));
        Rig {
            handler,
            sessions,
            lockout,
            audit,
            users,
            clock,
            metrics,
            delay,
        }
    }
}

impl Rig {
    /// The time of the clock.
    pub(crate) fn now(&self) -> SystemTime {
        self.clock.now()
    }
}
