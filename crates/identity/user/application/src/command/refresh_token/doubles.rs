//! Doubles of the ports of the refresh, and a handler assembled from them.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use shared_domain::Clock as _;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::InMemoryUsers;
use user_domain::credential::{TokenGenerator, TokenHash};
use user_domain::session::{
    ClientContext, PendingTwoFactor, RefreshToken, RevocationReason, RevokedCount, Session,
    SessionStore, SessionStoreError,
};

use super::{RefreshSettings, RefreshTokenHandler};
use crate::command::sign_in::doubles::{FixedIssuer, RecordedAudit, USER_ID, user};
use crate::command::sign_in::session::SessionPorts;

/// The settings of the tests: the production values.
pub(crate) const SETTINGS: RefreshSettings = RefreshSettings {
    refresh_token_lifetime: Duration::from_hours(720),
    grace_window: Duration::from_secs(60),
};

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a parallel refresh does to the tokens before the guard of the refresh under test runs.
pub(crate) type ParallelRefresh = fn(&mut Vec<RefreshToken>, SystemTime);

/// What a [`MemoryStore`] refuses to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Failing {
    FindSession,
    FindToken,
    ListTokens,
    MarkRotated,
    MarkGrace,
    Insert,
    Supersede,
    Revoke,
}

/// A session store that keeps rows in memory and applies the guards of the real one.
#[derive(Debug, Default)]
pub(crate) struct MemoryStore {
    pub(crate) sessions: Mutex<Vec<Session>>,
    pub(crate) tokens: Mutex<Vec<RefreshToken>>,
    pub(crate) failing: Option<Failing>,
    /// Makes `mark_rotated_if_active` answer `false` once, as if a parallel refresh won, after
    /// running the closure on the tokens (which plays that parallel refresh).
    pub(crate) lose_rotation_to: Mutex<Option<ParallelRefresh>>,
    /// Makes `mark_rotated_if_active` answer `false` without changing anything.
    pub(crate) refuse_rotation: bool,
    /// Makes `mark_grace_used_if_eligible` answer `false`, as if a parallel reuse won.
    pub(crate) lose_grace: bool,
}

impl MemoryStore {
    fn refuse(&self, operation: Failing) -> Result<(), SessionStoreError> {
        if self.failing == Some(operation) {
            Err(SessionStoreError)
        } else {
            Ok(())
        }
    }

    pub(crate) fn token(&self, hash: &str) -> RefreshToken {
        locked(&self.tokens)
            .iter()
            .find(|token| token.token_hash == hash)
            .cloned()
            .expect("the token is stored")
    }

    pub(crate) fn session(&self, id: &str) -> Session {
        locked(&self.sessions)
            .iter()
            .find(|session| session.id == id)
            .cloned()
            .expect("the session is stored")
    }

    pub(crate) fn with_token<R>(
        &self,
        hash: &str,
        change: impl FnOnce(&mut RefreshToken) -> R,
    ) -> R {
        let mut tokens = locked(&self.tokens);
        let token = tokens
            .iter_mut()
            .find(|token| token.token_hash == hash)
            .expect("the token is stored");
        let result = change(token);
        drop(tokens);
        result
    }

    pub(crate) fn active_tokens(&self) -> usize {
        locked(&self.tokens)
            .iter()
            .filter(|token| !token.is_rotated() && !token.is_revoked())
            .count()
    }
}

#[async_trait]
impl SessionStore for MemoryStore {
    async fn insert_session(&self, session: &Session) -> Result<(), SessionStoreError> {
        locked(&self.sessions).push(session.clone());
        Ok(())
    }

    async fn find_session(
        &self,
        id: &str,
        now: SystemTime,
    ) -> Result<Option<Session>, SessionStoreError> {
        self.refuse(Failing::FindSession)?;
        Ok(locked(&self.sessions)
            .iter()
            .find(|session| session.id == id && now <= session.expires_at)
            .cloned())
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
        id: &str,
        at: SystemTime,
        reason: RevocationReason,
    ) -> Result<(), SessionStoreError> {
        self.refuse(Failing::Revoke)?;
        for session in locked(&self.sessions)
            .iter_mut()
            .filter(|session| session.id == id)
        {
            session.revoke(at, reason);
        }
        for token in locked(&self.tokens)
            .iter_mut()
            .filter(|token| token.session_id == id && !token.is_revoked())
        {
            token.revoked_at = Some(at);
            token.revoked_reason = Some(reason);
        }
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
        self.refuse(Failing::Insert)?;
        locked(&self.tokens).push(token.clone());
        Ok(())
    }

    async fn find_refresh_token(
        &self,
        token_hash: &str,
        now: SystemTime,
    ) -> Result<Option<RefreshToken>, SessionStoreError> {
        self.refuse(Failing::FindToken)?;
        Ok(locked(&self.tokens)
            .iter()
            .find(|token| token.token_hash == token_hash && !token.is_expired(now))
            .cloned())
    }

    async fn refresh_tokens_of_session(
        &self,
        session_id: &str,
    ) -> Result<Vec<RefreshToken>, SessionStoreError> {
        self.refuse(Failing::ListTokens)?;
        Ok(locked(&self.tokens)
            .iter()
            .filter(|token| token.session_id == session_id)
            .cloned()
            .collect())
    }

    async fn mark_rotated_if_active(
        &self,
        token_hash: &str,
        at: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        self.refuse(Failing::MarkRotated)?;
        let parallel = locked(&self.lose_rotation_to).take();
        if let Some(parallel) = parallel {
            parallel(&mut locked(&self.tokens), at);
        }
        if self.refuse_rotation {
            return Ok(false);
        }
        let mut tokens = locked(&self.tokens);
        Ok(tokens
            .iter_mut()
            .find(|token| token.token_hash == token_hash)
            .is_some_and(|token| {
                let active = !token.is_rotated() && !token.is_revoked() && !token.is_expired(at);
                if active {
                    token.rotated_at = Some(at);
                }
                active
            }))
    }

    async fn rotate_refresh_token(
        &self,
        old_token_hash: &str,
        new_token: &RefreshToken,
        at: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        // All or nothing, as the one statement of the real store: a refusal of any step leaves
        // every row as it was, so a failed rotation never strands the session without a successor.
        self.refuse(Failing::MarkRotated)?;
        self.refuse(Failing::Insert)?;
        self.refuse(Failing::Supersede)?;
        if !self.mark_rotated_if_active(old_token_hash, at).await? {
            return Ok(false);
        }
        self.insert_refresh_token(new_token).await?;
        self.supersede_active(&new_token.session_id, &new_token.id, at)
            .await?;
        Ok(true)
    }

    async fn mark_grace_used_if_eligible(
        &self,
        token_hash: &str,
        window_started_at: SystemTime,
        now: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        self.refuse(Failing::MarkGrace)?;
        if self.lose_grace {
            return Ok(false);
        }
        let mut tokens = locked(&self.tokens);
        Ok(tokens
            .iter_mut()
            .find(|token| token.token_hash == token_hash)
            .is_some_and(|token| {
                let eligible = token.rotated_at.is_some_and(|at| at >= window_started_at)
                    && !token.grace_used
                    && !token.is_revoked()
                    && !token.is_expired(now);
                token.grace_used |= eligible;
                eligible
            }))
    }

    async fn supersede_active(
        &self,
        session_id: &str,
        except_token_id: &str,
        at: SystemTime,
    ) -> Result<u64, SessionStoreError> {
        self.refuse(Failing::Supersede)?;
        let mut count: u64 = 0;
        for token in locked(&self.tokens).iter_mut().filter(|token| {
            token.session_id == session_id
                && token.id != except_token_id
                && !token.is_rotated()
                && !token.is_revoked()
        }) {
            token.rotated_at = Some(at);
            token.grace_used = true;
            count = count.saturating_add(1);
        }
        Ok(count)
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

    async fn release_pending_attempt(&self, _id: &str) -> Result<(), SessionStoreError> {
        Ok(())
    }

    async fn delete_pending_two_factor(&self, _id: &str) -> Result<bool, SessionStoreError> {
        Ok(false)
    }
}

/// Hands out `secret-1`, `secret-2`, ... and digests to `digest:<secret>`.
#[derive(Debug, Default)]
pub(crate) struct CountingSecrets(Mutex<u32>);

impl TokenGenerator for CountingSecrets {
    fn generate(&self, _byte_length: usize) -> String {
        let mut count = locked(&self.0);
        *count = count.saturating_add(1);
        let number = *count;
        drop(count);
        format!("secret-{number}")
    }

    fn generate_url_safe(&self, byte_length: usize) -> String {
        self.generate(byte_length)
    }
}

impl TokenHash for CountingSecrets {
    fn digest(&self, token: &str) -> String {
        format!("digest:{token}")
    }

    fn matches(&self, candidate: &str, stored_hash: &str) -> bool {
        self.digest(candidate) == stored_hash
    }
}

/// The id of the session of the tests.
pub(crate) const SESSION_ID: &str = "018dd6ba-e901-7a8c-b27d-65d122caca00";

/// Everything a test looks at after a refresh.
pub(crate) struct Rig {
    pub(crate) handler: RefreshTokenHandler,
    pub(crate) store: Arc<MemoryStore>,
    pub(crate) audit: Arc<RecordedAudit>,
    pub(crate) clock: Arc<FakeClock>,
}

/// The parts of a rig that a test replaces.
pub(crate) struct Parts {
    pub(crate) users: InMemoryUsers,
    pub(crate) store: MemoryStore,
    pub(crate) issuer: FixedIssuer,
}

impl Default for Parts {
    fn default() -> Self {
        Self {
            users: InMemoryUsers::new().with(user(false, "plain:unused")),
            store: MemoryStore::default(),
            issuer: FixedIssuer { failing: false },
        }
    }
}

impl Parts {
    /// The rig over these parts, with one session of the user and one active token, `secret-0`.
    pub(crate) fn rig(self) -> Rig {
        let clock = Arc::new(FakeClock::at(
            SystemTime::UNIX_EPOCH
                .checked_add(Duration::from_secs(1_000))
                .unwrap(),
        ));
        let store = Arc::new(self.store);
        let now = clock.now();
        locked(&store.sessions).push(Session::open(
            SESSION_ID.to_owned(),
            USER_ID.to_owned(),
            ClientContext {
                ip_address: "203.0.113.7".to_owned(),
                user_agent: "tests".to_owned(),
            },
            (now, now.checked_add(Duration::from_mins(15)).unwrap()),
            false,
        ));
        locked(&store.tokens).push(RefreshToken::issue(
            "token-0".to_owned(),
            SESSION_ID.to_owned(),
            USER_ID.to_owned(),
            "digest:secret-0".to_owned(),
            now.checked_add(Duration::from_secs(3_600)).unwrap(),
        ));
        let audit = Arc::new(RecordedAudit::default());
        let handler = RefreshTokenHandler::new(
            Arc::new(self.users),
            SessionPorts {
                sessions: Arc::<MemoryStore>::clone(&store),
                access_tokens: Arc::new(self.issuer),
                tokens: Arc::new(CountingSecrets::default()),
                hashes: Arc::new(CountingSecrets::default()),
                clock: Arc::<FakeClock>::clone(&clock),
                ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
            },
            SETTINGS,
            Arc::<RecordedAudit>::clone(&audit),
        );
        Rig {
            handler,
            store,
            audit,
            clock,
        }
    }
}

impl Rig {
    /// The time of the clock.
    pub(crate) fn now(&self) -> SystemTime {
        self.clock.now()
    }
}
