//! Doubles of the ports of the two-factor use cases, and the four handlers assembled from them.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use crate::session_guard::SessionGuard;
use async_trait::async_trait;
use shared_domain::port::outbox::OutboxMessage;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::{InMemoryUsers, record};
use user_domain::access_token::{Principal, ROLE_USER};
use user_domain::credential::{CipherError, HashingFailed, RecoveryCodeHasher, SecretCipher};
use user_domain::lockout::LockoutStoreError;
use user_domain::lockout::second_factor::{FailureOutcome, SecondFactorGuard, SecondFactorPolicy};
use user_domain::notification::{NotificationQueue, NotificationQueueError};
use user_domain::session::{
    PendingTwoFactor, RefreshToken, RevocationReason, RevokedCount, Session, SessionStore,
    SessionStoreError,
};
use user_domain::two_factor::{
    Enabling, EnablingEvents, EnrollmentError, EventsFailed, RecoveryCode, RecoveryCodeGenerator,
    TotpGenerator, TotpSetup, TotpVerifier, TwoFactorEnrollment, TwoFactorStore,
    TwoFactorStoreError,
};
use user_domain::user::{
    SavedUser, User, UserColumn, UserRecord, UserRepository, UserRepositoryError,
};

use super::{CheckerPorts, CodeChecker, RecoveryCodeIssuer, SecondFactorLockout};
use crate::command::confirm_two_factor::{ConfirmPorts, ConfirmTwoFactorHandler};
use crate::command::disable_two_factor::{DisablePorts, DisableTwoFactorHandler};
use crate::command::regenerate_recovery_codes::{RegeneratePorts, RegenerateRecoveryCodesHandler};
use crate::command::setup_two_factor::{SetupPorts, SetupTwoFactorHandler};
use crate::command::sign_in::doubles::RecordedAudit;
use crate::subscriber::account_notifications::AccountNotificationSettings;

/// The identifier of the user of the tests.
pub(crate) const USER_ID: &str = "018dd6ba-e901-7a8c-b27d-65d122caca6b";
/// The address of the user of the tests.
pub(crate) const EMAIL: &str = "user@example.com";
/// The secret that the double of the generator creates.
pub(crate) const SECRET: &str = "BASE32SECRET";
/// The stored form of [`SECRET`].
pub(crate) const ENCRYPTED: &str = "enc:BASE32SECRET";
/// The code that the double of the verifier accepts.
pub(crate) const CODE: &str = "123456";
/// The time step of [`CODE`] at [`now`].
pub(crate) const STEP: i64 = 33;
/// The code of the time step after [`STEP`].
pub(crate) const NEXT_CODE: &str = "654321";
/// The identifier of the session of the caller.
pub(crate) const SESSION_ID: &str = "session-1";
/// The topic of the events.
pub(crate) const TOPIC: &str = "user.events";

/// The time of the tests: 1 000 s after the epoch, which is the time step [`STEP`].
pub(crate) fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(1_000))
        .unwrap()
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The caller of the tests: the user with `ROLE_USER` and [`SESSION_ID`].
pub(crate) fn caller() -> Principal {
    Principal::new(
        USER_ID.to_owned(),
        Some(SESSION_ID.to_owned()),
        vec![ROLE_USER.to_owned()],
    )
}

/// The stored state of the user: with the secret and, when `enabled`, two-factor authentication on.
pub(crate) fn user_record(enabled: bool, secret: Option<&str>) -> UserRecord {
    UserRecord {
        two_factor_enabled: enabled,
        two_factor_secret: secret.map(str::to_owned),
        ..record(USER_ID, EMAIL)
    }
}

/// The users, with a save that can be made to fail.
#[derive(Debug)]
pub(crate) struct GatedUsers {
    pub(crate) inner: InMemoryUsers,
    pub(crate) save_fails: bool,
}

#[async_trait]
impl UserRepository for GatedUsers {
    async fn save(&self, user: &User) -> Result<SavedUser, UserRepositoryError> {
        if self.save_fails {
            Err(UserRepositoryError::Unavailable)
        } else {
            self.inner.save(user).await
        }
    }

    async fn update_column(
        &self,
        user: &User,
        column: UserColumn<'_>,
    ) -> Result<(), UserRepositoryError> {
        if self.save_fails {
            Err(UserRepositoryError::Unavailable)
        } else {
            self.inner.update_column(user, column).await
        }
    }

    async fn delete(&self, user: &User) -> Result<(), UserRepositoryError> {
        self.inner.delete(user).await
    }

    async fn find_by_id(&self, id: &str) -> Result<Option<User>, UserRepositoryError> {
        self.inner.find_by_id(id).await
    }

    async fn find_by_email(&self, email: &str) -> Result<Option<User>, UserRepositoryError> {
        self.inner.find_by_email(email).await
    }

    async fn find_by_email_case_insensitive(
        &self,
        email: &str,
    ) -> Result<Vec<User>, UserRepositoryError> {
        self.inner.find_by_email_case_insensitive(email).await
    }

    async fn find_by_emails(&self, emails: &[String]) -> Result<Vec<User>, UserRepositoryError> {
        self.inner.find_by_emails(emails).await
    }
}

/// Creates [`SECRET`] and accepts [`CODE`] for it.
#[derive(Debug)]
pub(crate) struct FixedTotp;

impl TotpGenerator for FixedTotp {
    fn create(&self, label: &str) -> TotpSetup {
        TotpSetup {
            secret: SECRET.to_owned(),
            otpauth_uri: format!("otpauth://totp/{label}?secret={SECRET}"),
        }
    }
}

impl TotpVerifier for FixedTotp {
    fn resolve_accepted_timestep(&self, secret: &str, code: &str, _now: SystemTime) -> Option<i64> {
        match (secret, code) {
            (SECRET, CODE) => Some(STEP),
            (SECRET, NEXT_CODE) => Some(STEP + 1),
            _ => None,
        }
    }
}

/// Encrypts to `enc:<text>`; anything else does not decrypt.
#[derive(Debug, Default)]
pub(crate) struct PrefixCipher {
    pub(crate) failing: bool,
}

impl SecretCipher for PrefixCipher {
    fn encrypt(&self, plaintext: &str) -> Result<String, CipherError> {
        if self.failing {
            Err(CipherError::EncryptionFailed)
        } else {
            Ok(format!("enc:{plaintext}"))
        }
    }

    fn decrypt(&self, payload: &str) -> Result<String, CipherError> {
        payload
            .strip_prefix("enc:")
            .map(str::to_owned)
            .ok_or(CipherError::MalformedPayload)
    }
}

/// Hashes to `hash:<code>`.
#[derive(Debug, Default)]
pub(crate) struct PrefixHasher {
    pub(crate) failing: bool,
    /// The queue of the hasher is full: every check is refused without running.
    pub(crate) busy: bool,
}

#[async_trait]
impl RecoveryCodeHasher for PrefixHasher {
    async fn hash(&self, code: &str) -> Result<String, HashingFailed> {
        self.answer(format!("hash:{code}"))
    }

    async fn matches(&self, code: &str, hash: &str) -> Result<bool, HashingFailed> {
        self.answer(hash == format!("hash:{code}"))
    }
}

impl PrefixHasher {
    fn answer<T>(&self, value: T) -> Result<T, HashingFailed> {
        if self.busy {
            Err(HashingFailed::busy())
        } else if self.failing {
            Err(HashingFailed {
                reason: "double".to_owned(),
            })
        } else {
            Ok(value)
        }
    }
}

/// Generates `AAAA-0000`, `AAAA-0001`, … in the format of the recovery codes.
#[derive(Debug, Default)]
pub(crate) struct CountingCodes(AtomicU64);

impl RecoveryCodeGenerator for CountingCodes {
    fn generate(&self) -> String {
        format!("AAAA-{:04}", self.0.fetch_add(1, Ordering::SeqCst))
    }
}

/// The recovery codes and the replay guard in memory.
#[derive(Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one switch per operation that a test makes fail"
)]
pub(crate) struct MemoryStore {
    pub(crate) codes: Mutex<Vec<RecoveryCode>>,
    pub(crate) last_step: Mutex<Option<i64>>,
    pub(crate) failing: bool,
    /// Another attempt marks every code first: the conditional write changes nothing.
    pub(crate) lose_race: bool,
    /// Marking a code as used fails, though the reads work.
    pub(crate) marking_fails: bool,
}

impl MemoryStore {
    fn check(&self) -> Result<(), TwoFactorStoreError> {
        if self.failing {
            Err(TwoFactorStoreError)
        } else {
            Ok(())
        }
    }

    /// The stored codes.
    pub(crate) fn stored(&self) -> Vec<RecoveryCode> {
        locked(&self.codes).clone()
    }

    /// Stores `code` for the user of the tests.
    pub(crate) fn put(&self, id: &str, code: &str, used: bool) {
        let mut row = RecoveryCode::new(id.to_owned(), USER_ID.to_owned(), format!("hash:{code}"));
        if used {
            row.mark_as_used(now());
        }
        locked(&self.codes).push(row);
    }
}

#[async_trait]
impl TwoFactorStore for MemoryStore {
    async fn replace_recovery_codes(
        &self,
        _user_id: &str,
        codes: &[RecoveryCode],
    ) -> Result<(), TwoFactorStoreError> {
        self.check()?;
        *locked(&self.codes) = codes.to_vec();
        Ok(())
    }

    async fn find_recovery_codes(
        &self,
        _user_id: &str,
    ) -> Result<Vec<RecoveryCode>, TwoFactorStoreError> {
        self.check()?;
        Ok(self.stored())
    }

    async fn count_unused_recovery_codes(
        &self,
        _user_id: &str,
    ) -> Result<u64, TwoFactorStoreError> {
        self.check()?;
        Ok(self
            .stored()
            .iter()
            .filter(|code| !code.is_used())
            .count()
            .try_into()
            .unwrap_or(u64::MAX))
    }

    async fn mark_recovery_code_used(
        &self,
        id: &str,
        used_at: SystemTime,
    ) -> Result<bool, TwoFactorStoreError> {
        self.check()?;
        if self.marking_fails {
            return Err(TwoFactorStoreError);
        }
        if self.lose_race {
            return Ok(false);
        }
        let marked = locked(&self.codes)
            .iter_mut()
            .find(|code| code.id == id && !code.is_used())
            .map(|code| code.mark_as_used(used_at))
            .is_some();
        Ok(marked)
    }

    async fn delete_recovery_codes(&self, _user_id: &str) -> Result<u64, TwoFactorStoreError> {
        self.check()?;
        let deleted = {
            let mut codes = locked(&self.codes);
            let deleted = codes.len().try_into().unwrap_or(u64::MAX);
            codes.clear();
            deleted
        };
        Ok(deleted)
    }

    async fn advance_totp_timestep(
        &self,
        _user_id: &str,
        timestep: i64,
    ) -> Result<bool, TwoFactorStoreError> {
        self.check()?;
        let mut last = locked(&self.last_step);
        let fresh = !last.is_some_and(|accepted| accepted >= timestep);
        if fresh {
            *last = Some(timestep);
        }
        drop(last);
        Ok(fresh)
    }
}

/// What a call of [`FakeEnrollment::enable`] stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Enabled {
    pub(crate) user: UserRecord,
    pub(crate) codes: Vec<RecoveryCode>,
    pub(crate) keep_session_id: Option<String>,
    pub(crate) at: SystemTime,
    pub(crate) messages: Vec<OutboxMessage>,
}

/// Keeps what the two changes would store, and calls the builder of the events as the store does.
#[derive(Debug, Default)]
pub(crate) struct FakeEnrollment {
    pub(crate) enabled: Mutex<Vec<Enabled>>,
    pub(crate) disabled: Mutex<Vec<(UserRecord, Vec<OutboxMessage>)>>,
    /// The number of sessions that the revocation reports.
    pub(crate) revoked: u64,
    pub(crate) failing: bool,
    /// The store reports that another confirmation of the account was stored first.
    pub(crate) already_enabled: bool,
    /// Where a setup stores the secret.
    pub(crate) users: Option<Arc<GatedUsers>>,
    /// Where new recovery codes are stored.
    pub(crate) store: Option<Arc<MemoryStore>>,
}

#[async_trait]
impl TwoFactorEnrollment for FakeEnrollment {
    async fn set_up(&self, user: &User) -> Result<(), EnrollmentError> {
        let users = self.users.as_ref().ok_or(EnrollmentError::Unavailable)?;
        users
            .update_column(user, UserColumn::TwoFactorSecret)
            .await
            .map_err(|_failure| EnrollmentError::Unavailable)
    }

    async fn replace_codes(
        &self,
        user: &User,
        codes: &[RecoveryCode],
    ) -> Result<(), EnrollmentError> {
        let store = self.store.as_ref().ok_or(EnrollmentError::Unavailable)?;
        store
            .replace_recovery_codes(&user.id().to_string(), codes)
            .await
            .map_err(|_failure| EnrollmentError::Unavailable)
    }

    async fn enable(
        &self,
        enabling: &Enabling<'_>,
        events: EnablingEvents<'_>,
    ) -> Result<(), EnrollmentError> {
        if self.failing {
            return Err(EnrollmentError::Unavailable);
        }
        if self.already_enabled {
            return Err(EnrollmentError::AlreadyEnabled);
        }
        let messages = events(RevokedCount {
            sessions: self.revoked,
            refresh_tokens: 0,
        })?;
        locked(&self.enabled).push(Enabled {
            user: enabling.user.record().clone(),
            codes: enabling.codes.to_vec(),
            keep_session_id: enabling.keep_session_id.map(str::to_owned),
            at: enabling.at,
            messages,
        });
        Ok(())
    }

    async fn disable(&self, user: &User, events: &[OutboxMessage]) -> Result<(), EnrollmentError> {
        if self.failing {
            return Err(EnrollmentError::Events(EventsFailed));
        }
        locked(&self.disabled).push((user.record().clone(), events.to_vec()));
        Ok(())
    }
}

/// Answers `session` to a lookup, or fails; refuses to write anything else.
#[derive(Debug, Default)]
pub(crate) struct FoundSession {
    pub(crate) session: Option<Session>,
    pub(crate) failing: bool,
}

/// A session of the user that was opened `age` before [`now`].
pub(crate) fn session_aged(age: Duration) -> Session {
    let opened = now().checked_sub(age).unwrap();
    Session {
        id: SESSION_ID.to_owned(),
        user_id: USER_ID.to_owned(),
        ip_address: "203.0.113.7".to_owned(),
        user_agent: "tests".to_owned(),
        created_at: opened,
        expires_at: opened.checked_add(Duration::from_mins(15)).unwrap(),
        revoked_at: None,
        revoked_reason: None,
        remember_me: false,
    }
}

#[async_trait]
impl SessionStore for FoundSession {
    async fn insert_session(&self, _session: &Session) -> Result<(), SessionStoreError> {
        Ok(())
    }

    async fn find_session(
        &self,
        _id: &str,
        _now: SystemTime,
    ) -> Result<Option<Session>, SessionStoreError> {
        if self.failing {
            Err(SessionStoreError)
        } else {
            Ok(self.session.clone())
        }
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

    async fn delete_pending_two_factor(&self, _id: &str) -> Result<bool, SessionStoreError> {
        Ok(false)
    }
}

/// What a [`MemoryGuard`] refuses to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GuardFails {
    Never,
    Reading,
    Counting,
    Clearing,
}

/// A second-factor guard that locks after `limit` wrong codes, with the state a test looks at.
#[derive(Debug)]
pub(crate) struct MemoryGuard {
    pub(crate) limit: u32,
    pub(crate) failures: Mutex<u32>,
    pub(crate) lock: Mutex<bool>,
    pub(crate) notified: Mutex<bool>,
    pub(crate) clears: Mutex<u32>,
    pub(crate) fails: GuardFails,
}

impl MemoryGuard {
    pub(crate) fn new(limit: u32) -> Self {
        Self {
            limit,
            failures: Mutex::new(0),
            lock: Mutex::new(false),
            notified: Mutex::new(false),
            clears: Mutex::new(0),
            fails: GuardFails::Never,
        }
    }

    fn refuse(&self, operation: GuardFails) -> Result<(), LockoutStoreError> {
        if self.fails == operation {
            Err(LockoutStoreError {
                retry_after: Duration::from_secs(5),
            })
        } else {
            Ok(())
        }
    }

    pub(crate) fn failures(&self) -> u32 {
        *locked(&self.failures)
    }

    pub(crate) fn is_set(&self) -> bool {
        *locked(&self.lock)
    }
}

#[async_trait]
impl SecondFactorGuard for MemoryGuard {
    fn policy(&self) -> SecondFactorPolicy {
        SecondFactorPolicy {
            max_failures: self.limit,
            window: Duration::from_mins(15),
        }
    }

    async fn is_locked(&self, _user_id: &str) -> Result<bool, LockoutStoreError> {
        self.refuse(GuardFails::Reading)?;
        Ok(self.is_set())
    }

    async fn record_failure(&self, _user_id: &str) -> Result<FailureOutcome, LockoutStoreError> {
        self.refuse(GuardFails::Counting)?;
        if self.is_set() {
            return Ok(FailureOutcome::Locked { fresh: false });
        }
        let reached = {
            let mut failures = locked(&self.failures);
            *failures = failures.saturating_add(1);
            if *failures < self.limit {
                false
            } else {
                *failures = 0;
                true
            }
        };
        if !reached {
            return Ok(FailureOutcome::Counted);
        }
        *locked(&self.lock) = true;
        let fresh = {
            let mut notified = locked(&self.notified);
            let fresh = !*notified;
            *notified = true;
            fresh
        };
        Ok(FailureOutcome::Locked { fresh })
    }

    async fn clear(&self, _user_id: &str) -> Result<(), LockoutStoreError> {
        self.refuse(GuardFails::Clearing)?;
        *locked(&self.failures) = 0;
        {
            let mut clears = locked(&self.clears);
            *clears = clears.saturating_add(1);
        }
        Ok(())
    }
}

/// A notification queue that keeps what it is given, or refuses it.
#[derive(Debug, Default)]
pub(crate) struct MemoryQueue {
    pub(crate) messages: Mutex<Vec<OutboxMessage>>,
    pub(crate) failing: bool,
}

#[async_trait]
impl NotificationQueue for MemoryQueue {
    async fn queue(&self, message: OutboxMessage) -> Result<(), NotificationQueueError> {
        if self.failing {
            return Err(NotificationQueueError);
        }
        locked(&self.messages).push(message);
        Ok(())
    }
}

/// The lockout over `guard` and `queue`, telling the owner when `enabled`.
pub(crate) fn lockout_of(
    guard: &Arc<MemoryGuard>,
    queue: &Arc<MemoryQueue>,
    enabled: bool,
) -> SecondFactorLockout {
    SecondFactorLockout::new(
        Arc::<MemoryGuard>::clone(guard),
        Arc::<MemoryQueue>::clone(queue),
        AccountNotificationSettings {
            enabled,
            topic: "notifications".to_owned(),
        },
        Arc::new(FakeClock::at(now())),
        Arc::new(SequenceUuidGenerator::starting_at(5_000)),
    )
}

/// A lockout that never locks within a test: ten wrong codes are far more than a test makes.
pub(crate) fn open_lockout() -> SecondFactorLockout {
    lockout_of(
        &Arc::new(MemoryGuard::new(10)),
        &Arc::new(MemoryQueue::default()),
        true,
    )
}

/// The parts of a rig that a test replaces.
pub(crate) struct Parts {
    pub(crate) users: InMemoryUsers,
    pub(crate) save_fails: bool,
    pub(crate) store: MemoryStore,
    pub(crate) enrollment: FakeEnrollment,
    pub(crate) sessions: FoundSession,
    pub(crate) cipher: PrefixCipher,
    pub(crate) hasher: PrefixHasher,
    pub(crate) now: SystemTime,
    pub(crate) guard: MemoryGuard,
    pub(crate) queue: MemoryQueue,
    pub(crate) notices_enabled: bool,
}

impl Parts {
    /// The parts around a user with `record`.
    pub(crate) fn of(record: UserRecord) -> Self {
        Self {
            users: InMemoryUsers::new().with(record),
            save_fails: false,
            store: MemoryStore::default(),
            enrollment: FakeEnrollment::default(),
            sessions: FoundSession {
                session: Some(session_aged(Duration::from_secs(10))),
                failing: false,
            },
            cipher: PrefixCipher::default(),
            hasher: PrefixHasher::default(),
            now: now(),
            guard: MemoryGuard::new(10),
            queue: MemoryQueue::default(),
            notices_enabled: true,
        }
    }

    /// A user that started the setup: a secret, two-factor authentication still off.
    pub(crate) fn started() -> Self {
        Self::of(user_record(false, Some(ENCRYPTED)))
    }

    /// A user with two-factor authentication on.
    pub(crate) fn enabled() -> Self {
        Self::of(user_record(true, Some(ENCRYPTED)))
    }

    /// The rig over these parts.
    pub(crate) fn rig(self) -> Rig {
        let users = Arc::new(GatedUsers {
            inner: self.users,
            save_fails: self.save_fails,
        });
        let store = Arc::new(self.store);
        let enrollment = Arc::new(FakeEnrollment {
            users: Some(Arc::clone(&users)),
            store: Some(Arc::clone(&store)),
            ..self.enrollment
        });
        let audit = Arc::new(RecordedAudit::default());
        let clock = Arc::new(FakeClock::at(self.now));
        let cipher = Arc::new(self.cipher);
        let hasher = Arc::new(self.hasher);
        let ids = Arc::new(SequenceUuidGenerator::starting_at(1));
        let sessions = Arc::new(self.sessions);
        let guard = Arc::new(self.guard);
        let queue = Arc::new(self.queue);
        let checker = CodeChecker::new(CheckerPorts {
            totp: Arc::new(FixedTotp),
            cipher: Arc::<PrefixCipher>::clone(&cipher),
            store: Arc::<MemoryStore>::clone(&store),
            hasher: Arc::<PrefixHasher>::clone(&hasher),
            clock: Arc::<FakeClock>::clone(&clock),
            lockout: lockout_of(&guard, &queue, self.notices_enabled),
        });
        let issuer = RecoveryCodeIssuer::new(
            Arc::new(CountingCodes::default()),
            Arc::<PrefixHasher>::clone(&hasher),
            Arc::new(SequenceUuidGenerator::starting_at(1_000)),
        );
        Rig {
            setup: SetupTwoFactorHandler::new(SetupPorts {
                audit: Arc::<RecordedAudit>::clone(&audit),
                users: Arc::<GatedUsers>::clone(&users),
                totp: Arc::new(FixedTotp),
                cipher: Arc::<PrefixCipher>::clone(&cipher),
                sessions: Arc::<FoundSession>::clone(&sessions),
                enrollment: Arc::<FakeEnrollment>::clone(&enrollment),
                clock: Arc::<FakeClock>::clone(&clock),
            }),
            confirm: ConfirmTwoFactorHandler::new(
                ConfirmPorts {
                    users: Arc::<GatedUsers>::clone(&users),
                    session: SessionGuard::new(
                        Arc::<FoundSession>::clone(&sessions),
                        Arc::<FakeClock>::clone(&clock),
                    ),
                    checker: checker.clone(),
                    issuer: issuer.clone(),
                    enrollment: Arc::<FakeEnrollment>::clone(&enrollment),
                    clock: Arc::<FakeClock>::clone(&clock),
                    ids: Arc::<SequenceUuidGenerator>::clone(&ids),
                    audit: Arc::<RecordedAudit>::clone(&audit),
                },
                TOPIC.to_owned(),
            ),
            disable: DisableTwoFactorHandler::new(
                DisablePorts {
                    users: Arc::<GatedUsers>::clone(&users),
                    session: SessionGuard::new(
                        Arc::<FoundSession>::clone(&sessions),
                        Arc::<FakeClock>::clone(&clock),
                    ),
                    checker,
                    enrollment: Arc::<FakeEnrollment>::clone(&enrollment),
                    clock: Arc::<FakeClock>::clone(&clock),
                    ids,
                    audit: Arc::<RecordedAudit>::clone(&audit),
                },
                TOPIC.to_owned(),
            ),
            regenerate: RegenerateRecoveryCodesHandler::new(RegeneratePorts {
                audit: Arc::<RecordedAudit>::clone(&audit),
                users: Arc::<GatedUsers>::clone(&users),
                sessions,
                enrollment: Arc::<FakeEnrollment>::clone(&enrollment),
                issuer,
                clock,
            }),
            users,
            store,
            enrollment,
            audit,
            guard,
            queue,
        }
    }
}

/// The four handlers over doubles, and what a test looks at afterwards.
pub(crate) struct Rig {
    pub(crate) setup: SetupTwoFactorHandler,
    pub(crate) confirm: ConfirmTwoFactorHandler,
    pub(crate) disable: DisableTwoFactorHandler,
    pub(crate) regenerate: RegenerateRecoveryCodesHandler,
    pub(crate) users: Arc<GatedUsers>,
    pub(crate) store: Arc<MemoryStore>,
    pub(crate) enrollment: Arc<FakeEnrollment>,
    pub(crate) audit: Arc<RecordedAudit>,
    pub(crate) guard: Arc<MemoryGuard>,
    pub(crate) queue: Arc<MemoryQueue>,
}
