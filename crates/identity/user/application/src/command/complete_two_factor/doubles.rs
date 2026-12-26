//! Doubles of the ports of the completion of a sign-in, and a handler assembled from them.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use shared_domain::Clock as _;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::InMemoryUsers;
use user_domain::session::{
    ClientContext, PendingTwoFactor, RefreshToken, RevocationReason, RevokedCount, Session,
    SessionStore, SessionStoreError,
};
use user_domain::two_factor::TwoFactorStore;
use user_domain::user::{
    SavedUser, User, UserColumn, UserRecord, UserRepository, UserRepositoryError,
};

use super::{CompletePorts, CompleteTwoFactorHandler, CompleteTwoFactorRequest};
use crate::command::sign_in::SessionPorts;
use crate::command::sign_in::doubles::{FixedIssuer, FixedTokens, RecordedAudit, SETTINGS};
use crate::command::two_factor::doubles::{
    ENCRYPTED, FixedTotp, MemoryGuard, MemoryQueue, MemoryStore, PrefixCipher, PrefixHasher,
    USER_ID, lockout_of, now, user_record,
};
use crate::command::two_factor::{CheckerPorts, CodeChecker};

/// The identifier of the pending step of the tests.
pub(crate) const PENDING_ID: &str = "pending-1";

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a [`PendingSessions`] refuses to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Failing {
    /// The password changed after the account was read: nothing is stored.
    PasswordChanged,
    Find,
    Consume,
    CountFailure,
    Release,
    Delete,
    InsertSession,
    InsertToken,
}

/// The pending steps, sessions and refresh tokens in memory.
#[derive(Debug, Default)]
pub(crate) struct PendingSessions {
    pub(crate) pending: Mutex<Vec<PendingTwoFactor>>,
    pub(crate) sessions: Mutex<Vec<Session>>,
    pub(crate) tokens: Mutex<Vec<RefreshToken>>,
    pub(crate) failing: Option<Failing>,
    /// Another request takes the step between the lookup and the consume.
    pub(crate) taken_first: bool,
    /// The lookup answers a stale snapshot without the attempts that parallel requests already
    /// reserved.
    pub(crate) stale_snapshot: bool,
}

impl PendingSessions {
    fn refuse(&self, operation: Failing) -> Result<(), SessionStoreError> {
        if self.failing == Some(operation) {
            Err(SessionStoreError)
        } else {
            Ok(())
        }
    }

    /// The stored step `id`, whatever its time.
    pub(crate) fn step(&self, id: &str) -> Option<PendingTwoFactor> {
        locked(&self.pending)
            .iter()
            .find(|pending| pending.id == id)
            .cloned()
    }
}

#[async_trait]
impl SessionStore for PendingSessions {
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

    async fn insert_session(&self, session: &Session) -> Result<(), SessionStoreError> {
        self.refuse(Failing::InsertSession)?;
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

    async fn insert_refresh_token(&self, token: &RefreshToken) -> Result<(), SessionStoreError> {
        self.refuse(Failing::InsertToken)?;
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
        locked(&self.pending).push(pending.clone());
        Ok(())
    }

    async fn find_pending_two_factor(
        &self,
        id: &str,
        now: SystemTime,
    ) -> Result<Option<PendingTwoFactor>, SessionStoreError> {
        self.refuse(Failing::Find)?;
        Ok(self
            .step(id)
            .filter(|pending| pending.expires_at >= now)
            .map(|mut pending| {
                if self.stale_snapshot {
                    pending.failed_attempts = 0;
                }
                pending
            }))
    }

    async fn consume_pending_two_factor(
        &self,
        id: &str,
        now: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        self.refuse(Failing::Consume)?;
        if self.taken_first {
            return Ok(false);
        }
        let mut steps = locked(&self.pending);
        let before = steps.len();
        steps.retain(|pending| !(pending.id == id && pending.expires_at >= now));
        Ok(steps.len() < before)
    }

    async fn reserve_pending_attempt(
        &self,
        id: &str,
        now: SystemTime,
        max_attempts: u32,
    ) -> Result<Option<u32>, SessionStoreError> {
        self.refuse(Failing::CountFailure)?;
        let mut steps = locked(&self.pending);
        Ok(steps
            .iter_mut()
            .find(|pending| {
                pending.id == id
                    && pending.expires_at >= now
                    && pending.failed_attempts < max_attempts
            })
            .map(|pending| {
                pending.record_failed_attempt();
                pending.failed_attempts
            }))
    }

    async fn release_pending_attempt(&self, id: &str) -> Result<(), SessionStoreError> {
        self.refuse(Failing::Release)?;
        for pending in locked(&self.pending)
            .iter_mut()
            .filter(|step| step.id == id)
        {
            pending.failed_attempts = pending.failed_attempts.saturating_sub(1);
        }
        Ok(())
    }

    async fn delete_pending_two_factor(&self, id: &str) -> Result<bool, SessionStoreError> {
        self.refuse(Failing::Delete)?;
        let mut steps = locked(&self.pending);
        let before = steps.len();
        steps.retain(|pending| pending.id != id);
        Ok(steps.len() < before)
    }
}

/// The request of the client of the tests.
pub(crate) fn request(pending_session_id: &str, code: &str) -> CompleteTwoFactorRequest {
    CompleteTwoFactorRequest {
        pending_session_id: pending_session_id.to_owned(),
        two_factor_code: code.to_owned(),
        client: ClientContext {
            ip_address: "203.0.113.7".to_owned(),
            user_agent: "tests".to_owned(),
        },
    }
}

/// A step of the user of the tests that ends five minutes after [`now`].
pub(crate) fn step(remember_me: bool) -> PendingTwoFactor {
    let step = PendingTwoFactor::begin(PENDING_ID.to_owned(), USER_ID.to_owned(), now());
    if remember_me {
        step.with_remember_me()
    } else {
        step
    }
}

/// Everything a test looks at after a completion.
pub(crate) struct Rig {
    pub(crate) handler: CompleteTwoFactorHandler,
    pub(crate) sessions: Arc<PendingSessions>,
    pub(crate) store: Arc<MemoryStore>,
    pub(crate) audit: Arc<RecordedAudit>,
    pub(crate) clock: Arc<FakeClock>,
    pub(crate) guard: Arc<MemoryGuard>,
    pub(crate) queue: Arc<MemoryQueue>,
}

/// The parts of a rig that a test replaces.
pub(crate) struct Parts {
    pub(crate) users: InMemoryUsers,
    pub(crate) sessions: PendingSessions,
    pub(crate) store: MemoryStore,
    pub(crate) hasher: PrefixHasher,
    /// The store that counts the recovery codes that are left fails.
    pub(crate) count_fails: bool,
    /// The user store fails.
    pub(crate) users_fail: bool,
    /// The count of the wrong codes of the account.
    pub(crate) guard: MemoryGuard,
}

/// Answers every lookup with an error.
#[derive(Debug)]
pub(crate) struct UnavailableUsers;

#[async_trait]
impl UserRepository for UnavailableUsers {
    async fn save(&self, _user: &User) -> Result<SavedUser, UserRepositoryError> {
        Err(UserRepositoryError::Unavailable)
    }

    async fn update_column(
        &self,
        _user: &User,
        _column: UserColumn<'_>,
    ) -> Result<(), UserRepositoryError> {
        Err(UserRepositoryError::Unavailable)
    }

    async fn delete(&self, _user: &User) -> Result<(), UserRepositoryError> {
        Err(UserRepositoryError::Unavailable)
    }

    async fn find_by_id(&self, _id: &str) -> Result<Option<User>, UserRepositoryError> {
        Err(UserRepositoryError::Unavailable)
    }

    async fn find_by_email(&self, _email: &str) -> Result<Option<User>, UserRepositoryError> {
        Err(UserRepositoryError::Unavailable)
    }

    async fn find_by_email_case_insensitive(
        &self,
        _email: &str,
    ) -> Result<Vec<User>, UserRepositoryError> {
        Err(UserRepositoryError::Unavailable)
    }

    async fn find_by_emails(&self, _emails: &[String]) -> Result<Vec<User>, UserRepositoryError> {
        Err(UserRepositoryError::Unavailable)
    }
}

impl Parts {
    /// A user with two-factor authentication on and one pending step.
    pub(crate) fn pending(remember_me: bool) -> Self {
        Self::with_user(user_record(true, Some(ENCRYPTED)), Some(step(remember_me)))
    }

    /// `user` and, when given, `step`.
    pub(crate) fn with_user(user: UserRecord, step: Option<PendingTwoFactor>) -> Self {
        let sessions = PendingSessions::default();
        locked(&sessions.pending).extend(step);
        Self {
            users: InMemoryUsers::new().with(user),
            sessions,
            store: MemoryStore::default(),
            hasher: PrefixHasher::default(),
            count_fails: false,
            users_fail: false,
            guard: MemoryGuard::new(10),
        }
    }

    /// The rig over these parts.
    pub(crate) fn rig(self) -> Rig {
        let sessions = Arc::new(self.sessions);
        let store = Arc::new(self.store);
        let audit = Arc::new(RecordedAudit::default());
        let clock = Arc::new(FakeClock::at(now()));
        let guard = Arc::new(self.guard);
        let queue = Arc::new(MemoryQueue::default());
        let checker = CodeChecker::new(CheckerPorts {
            totp: Arc::new(FixedTotp),
            cipher: Arc::new(PrefixCipher::default()),
            store: Arc::<MemoryStore>::clone(&store),
            hasher: Arc::new(self.hasher),
            clock: Arc::<FakeClock>::clone(&clock),
            lockout: lockout_of(&guard, &queue, true),
        });
        let users: Arc<dyn UserRepository> = if self.users_fail {
            Arc::new(UnavailableUsers)
        } else {
            Arc::new(self.users)
        };
        let counted: Arc<dyn TwoFactorStore> = if self.count_fails {
            Arc::new(MemoryStore {
                failing: true,
                ..MemoryStore::default()
            })
        } else {
            Arc::<MemoryStore>::clone(&store)
        };
        let handler = CompleteTwoFactorHandler::new(
            CompletePorts {
                users,
                checker,
                store: counted,
                audit: Arc::<RecordedAudit>::clone(&audit),
            },
            SessionPorts {
                sessions: Arc::<PendingSessions>::clone(&sessions),
                access_tokens: Arc::new(FixedIssuer { failing: false }),
                tokens: Arc::new(FixedTokens),
                hashes: Arc::new(FixedTokens),
                clock: Arc::<FakeClock>::clone(&clock),
                ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
            },
            SETTINGS,
        );
        Rig {
            handler,
            sessions,
            store,
            audit,
            clock,
            guard,
            queue,
        }
    }
}

impl Rig {
    /// The time of the clock after `seconds` more.
    pub(crate) fn later(&self, seconds: u64) -> SystemTime {
        self.clock
            .now()
            .checked_add(Duration::from_secs(seconds))
            .unwrap()
    }
}
