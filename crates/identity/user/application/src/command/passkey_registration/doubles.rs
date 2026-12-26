//! Doubles of the ports of the passkey registration, and a handler assembled from them.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use async_trait::async_trait;
use shared_domain::port::outbox::OutboxMessage;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::{InMemoryUsers, record as user_record};
use user_domain::access_token::{Principal, ROLE_USER};
use user_domain::passkey::{
    GuardedSave, PasskeyChallenge, PasskeyChallengeStore, PasskeyCredential,
    PasskeyCredentialStore, PasskeyEventSink, PasskeyEventsFailed, PasskeyPurpose,
    PasskeyStoreError, PasskeyUsage,
};

use crate::command::sign_in::doubles::RecordedAudit;
use crate::command::two_factor::doubles::CLIENT;
use crate::step_up::StepUp;
use crate::step_up::doubles::recent;

use super::{CompletePasskeyRegistration, PasskeyRegistrationHandler, PasskeyRegistrationPorts};
pub(crate) use crate::command::passkey_sign_up::doubles::{
    CHALLENGE_ID, CREDENTIAL_ID, FakeVerifier, USER_ID, record, start,
};

/// The e-mail address of the account of the tests, as it is stored.
pub(crate) const EMAIL: &str = "Ann@Example.COM";

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A caller with `ROLE_USER` whose token names `subject`.
pub(crate) fn signed_in(subject: &str) -> Principal {
    Principal::new(
        subject.to_owned(),
        Some("session".to_owned()),
        vec![ROLE_USER.to_owned()],
    )
}

/// A caller without `ROLE_USER`.
pub(crate) fn service() -> Principal {
    Principal::new("billing".to_owned(), None, vec!["ROLE_SERVICE".to_owned()])
}

/// The outbox: keeps the messages, or refuses them.
#[derive(Debug, Default)]
pub(crate) struct RecordedEvents {
    pub(crate) messages: Mutex<Vec<OutboxMessage>>,
    pub(crate) failing: bool,
}

#[async_trait]
impl PasskeyEventSink for RecordedEvents {
    async fn append(&self, message: OutboxMessage) -> Result<(), PasskeyEventsFailed> {
        if self.failing {
            return Err(PasskeyEventsFailed);
        }
        locked(&self.messages).push(message);
        Ok(())
    }
}

impl RecordedEvents {
    /// The stored messages.
    pub(crate) fn all(&self) -> Vec<OutboxMessage> {
        locked(&self.messages).clone()
    }
}

/// Which call of a store fails.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Failing {
    #[default]
    Nothing,
    Everything,
    Delete,
}

/// Keeps the challenges; a claim consumes one, as the real store does.
#[derive(Debug, Default)]
pub(crate) struct MemoryChallenges {
    pub(crate) rows: Mutex<Vec<PasskeyChallenge>>,
    pub(crate) failing: Failing,
}

impl MemoryChallenges {
    fn check(&self) -> Result<(), PasskeyStoreError> {
        if self.failing == Failing::Everything {
            Err(PasskeyStoreError)
        } else {
            Ok(())
        }
    }

    pub(crate) fn only(&self) -> PasskeyChallenge {
        locked(&self.rows)[0].clone()
    }

    pub(crate) fn len(&self) -> usize {
        locked(&self.rows).len()
    }
}

#[async_trait]
impl PasskeyChallengeStore for MemoryChallenges {
    async fn save(&self, challenge: &PasskeyChallenge) -> Result<(), PasskeyStoreError> {
        self.check()?;
        locked(&self.rows).push(challenge.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: &str) -> Result<Option<PasskeyChallenge>, PasskeyStoreError> {
        self.check()?;
        Ok(locked(&self.rows).iter().find(|row| row.id == id).cloned())
    }

    async fn claim_active(
        &self,
        _id: &str,
        _purpose: PasskeyPurpose,
        _now: SystemTime,
    ) -> Result<Option<PasskeyChallenge>, PasskeyStoreError> {
        Ok(None)
    }

    async fn claim_active_for_user(
        &self,
        id: &str,
        purpose: PasskeyPurpose,
        user_id: &str,
        now: SystemTime,
    ) -> Result<Option<PasskeyChallenge>, PasskeyStoreError> {
        self.check()?;
        let mut rows = locked(&self.rows);
        let claimed = rows
            .iter_mut()
            .find(|row| {
                row.id == id
                    && row.purpose == purpose
                    && row.context.user_id.as_deref() == Some(user_id)
                    && !row.is_consumed()
                    && !row.is_expired(now)
            })
            .map(|row| {
                row.consumed_at = Some(now);
                row.clone()
            });
        drop(rows);
        Ok(claimed)
    }

    async fn delete(&self, id: &str) -> Result<bool, PasskeyStoreError> {
        if self.failing != Failing::Nothing {
            return Err(PasskeyStoreError);
        }
        let mut rows = locked(&self.rows);
        let before = rows.len();
        rows.retain(|row| row.id != id);
        let removed = rows.len() != before;
        drop(rows);
        Ok(removed)
    }

    async fn purge_expired(&self, _now: SystemTime) -> Result<u64, PasskeyStoreError> {
        Ok(0)
    }
}

/// Keeps the credentials; a second credential with one credential id is refused.
#[derive(Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one switch per failure that a test sets"
)]
pub(crate) struct MemoryCredentials {
    pub(crate) rows: Mutex<Vec<PasskeyCredential>>,
    pub(crate) failing: bool,
    /// Only the removal fails.
    pub(crate) delete_failing: bool,
    /// The password of the account changes before a guarded save.
    pub(crate) password_changed: bool,
}

impl MemoryCredentials {
    fn check(&self) -> Result<(), PasskeyStoreError> {
        if self.failing {
            Err(PasskeyStoreError)
        } else {
            Ok(())
        }
    }

    pub(crate) fn all(&self) -> Vec<PasskeyCredential> {
        locked(&self.rows).clone()
    }

    /// Stores `credential` unless its credential id is stored; answers whether it did.
    pub(crate) fn save(&self, credential: &PasskeyCredential) -> Result<bool, PasskeyStoreError> {
        self.check()?;
        let mut rows = locked(&self.rows);
        if rows
            .iter()
            .any(|row| row.record.credential_id == credential.record.credential_id)
        {
            return Ok(false);
        }
        rows.push(credential.clone());
        drop(rows);
        Ok(true)
    }
}

#[async_trait]
impl PasskeyCredentialStore for MemoryCredentials {
    async fn save_if_password(
        &self,
        credential: &PasskeyCredential,
        _expected_password_hash: &str,
    ) -> Result<GuardedSave, PasskeyStoreError> {
        if self.password_changed {
            return Ok(GuardedSave::PasswordChanged);
        }
        Ok(if self.save(credential)? {
            GuardedSave::Stored
        } else {
            GuardedSave::Taken
        })
    }

    async fn record_usage(
        &self,
        _credential: &PasskeyCredential,
        _expected: PasskeyUsage,
    ) -> Result<bool, PasskeyStoreError> {
        Ok(false)
    }

    async fn delete(&self, id: &str) -> Result<bool, PasskeyStoreError> {
        if self.delete_failing {
            return Err(PasskeyStoreError);
        }
        let mut rows = locked(&self.rows);
        let before = rows.len();
        rows.retain(|row| row.id != id);
        let removed = rows.len() != before;
        drop(rows);
        Ok(removed)
    }

    async fn delete_by_user_id(&self, user_id: &str) -> Result<u64, PasskeyStoreError> {
        let mut rows = locked(&self.rows);
        let before = rows.len();
        rows.retain(|row| row.user_id != user_id);
        let removed = before.saturating_sub(rows.len());
        drop(rows);
        Ok(u64::try_from(removed).unwrap_or(u64::MAX))
    }

    async fn find_by_credential_id(
        &self,
        credential_id: &str,
    ) -> Result<Option<PasskeyCredential>, PasskeyStoreError> {
        self.check()?;
        Ok(locked(&self.rows)
            .iter()
            .find(|row| row.record.credential_id == credential_id)
            .cloned())
    }

    async fn find_by_user_id(
        &self,
        user_id: &str,
    ) -> Result<Vec<PasskeyCredential>, PasskeyStoreError> {
        self.check()?;
        Ok(locked(&self.rows)
            .iter()
            .filter(|row| row.user_id == user_id)
            .cloned()
            .collect())
    }

    async fn exists_by_credential_id(
        &self,
        credential_id: &str,
    ) -> Result<bool, PasskeyStoreError> {
        Ok(self.find_by_credential_id(credential_id).await?.is_some())
    }
}

/// The parts of a rig that a test replaces.
pub(crate) struct Parts {
    pub(crate) users: InMemoryUsers,
    pub(crate) challenges: MemoryChallenges,
    pub(crate) credentials: MemoryCredentials,
    pub(crate) verifier: FakeVerifier,
    pub(crate) events: RecordedEvents,
    pub(crate) step_up: StepUp,
}

impl Default for Parts {
    fn default() -> Self {
        Self {
            users: InMemoryUsers::new().with(user_record(USER_ID, EMAIL)),
            challenges: MemoryChallenges::default(),
            credentials: MemoryCredentials::default(),
            verifier: FakeVerifier::default(),
            events: RecordedEvents::default(),
            step_up: recent(),
        }
    }
}

/// Everything a test looks at.
pub(crate) struct Rig {
    pub(crate) handler: PasskeyRegistrationHandler,
    pub(crate) challenges: Arc<MemoryChallenges>,
    pub(crate) credentials: Arc<MemoryCredentials>,
    pub(crate) verifier: Arc<FakeVerifier>,
    pub(crate) clock: Arc<FakeClock>,
    pub(crate) events: Arc<RecordedEvents>,
    pub(crate) audit: Arc<RecordedAudit>,
}

impl Parts {
    /// The rig over these parts.
    pub(crate) fn rig(self) -> Rig {
        let challenges = Arc::new(self.challenges);
        let credentials = Arc::new(self.credentials);
        let verifier = Arc::new(self.verifier);
        let clock = Arc::new(FakeClock::at(start()));
        let events = Arc::new(self.events);
        let audit = Arc::new(RecordedAudit::default());
        let handler = PasskeyRegistrationHandler::new(PasskeyRegistrationPorts {
            users: Arc::new(self.users),
            challenges: Arc::<MemoryChallenges>::clone(&challenges),
            credentials: Arc::<MemoryCredentials>::clone(&credentials),
            verifier: Arc::<FakeVerifier>::clone(&verifier),
            clock: Arc::<FakeClock>::clone(&clock),
            ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
            events: Arc::<RecordedEvents>::clone(&events),
            events_topic: "user.events.v1".to_owned(),
            audit: Arc::<RecordedAudit>::clone(&audit),
            step_up: self.step_up,
        });
        Rig {
            handler,
            challenges,
            credentials,
            verifier,
            clock,
            events,
            audit,
        }
    }
}

impl Rig {
    /// Puts a registration challenge issued to `user_id` into the store.
    pub(crate) fn with_challenge(self, user_id: &str) -> Self {
        locked(&self.challenges.rows).push(challenge(user_id));
        self
    }

    /// Puts a registration challenge of `user_id` that stays valid for `ttl` into the store.
    pub(crate) fn with_challenge_lasting(self, user_id: &str, ttl: std::time::Duration) -> Self {
        locked(&self.challenges.rows).push(challenge_lasting(user_id, ttl));
        self
    }
}

/// A registration challenge of the tests, issued at the start of the clock, valid for five
/// minutes.
pub(crate) fn challenge(user_id: &str) -> PasskeyChallenge {
    challenge_lasting(user_id, std::time::Duration::from_mins(5))
}

/// The registration challenge of the tests, valid for `ttl` from the start of the clock.
pub(crate) fn challenge_lasting(user_id: &str, ttl: std::time::Duration) -> PasskeyChallenge {
    use user_domain::passkey::{ChallengeContext, StartedCeremony};
    PasskeyChallenge::issue(
        CHALLENGE_ID.to_owned(),
        PasskeyPurpose::Registration,
        StartedCeremony {
            challenge: "Y2hhbGxlbmdl".to_owned(),
            options: "{}".to_owned(),
            state: "{}".to_owned(),
        },
        start(),
        ttl,
    )
    .with_context(ChallengeContext {
        email: Some("ann@example.com".to_owned()),
        initials: None,
        display_name: Some("AB".to_owned()),
        user_id: Some(user_id.to_owned()),
        remember_me: false,
    })
}

/// A request that completes the registration of the challenge of the tests.
pub(crate) fn complete(label: &str) -> CompletePasskeyRegistration {
    CompletePasskeyRegistration {
        challenge_id: CHALLENGE_ID.to_owned(),
        credential: serde_json::json!({"id": CREDENTIAL_ID, "response": {}}),
        label: label.to_owned(),
        client_address: CLIENT.to_owned(),
    }
}
