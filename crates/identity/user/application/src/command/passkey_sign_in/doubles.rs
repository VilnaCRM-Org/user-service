//! Doubles of the ports of the passkey sign-in, and a handler assembled from them.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::{InMemoryUsers, record};
use user_domain::passkey::{
    Backup, ChallengeContext, GuardedSave, PasskeyChallenge, PasskeyChallengeStore,
    PasskeyCredential, PasskeyCredentialStore, PasskeyError, PasskeyPurpose, PasskeyRecord,
    PasskeyStoreError, PasskeyUsage, PasskeyVerifier, StartedCeremony,
};
use user_domain::session::ClientContext;
use user_domain::user::UserRecord;

use super::{CompletePasskeySignIn, PasskeySignInHandler, PasskeySignInPorts};
use crate::command::sign_in::doubles::{
    CountingLockout, FixedIssuer, FixedTokens, MemorySessions, RecordedAudit, SETTINGS,
};
use crate::command::sign_in::session::SessionPorts;

/// The identifier of the user of the tests.
pub(crate) const USER_ID: &str = "00000000-0000-0000-0000-000000000002";
/// The address of the user of the tests.
pub(crate) const EMAIL: &str = "ann@example.com";
/// The identifier of the challenge of the tests.
pub(crate) const CHALLENGE_ID: &str = "challenge-1";
/// The credential id of the credential of the tests.
pub(crate) const CREDENTIAL_ID: &str = "Y3JlZA";

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The instant the clock of the tests starts at.
pub(crate) fn start() -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(1_700_000_000))
        .unwrap()
}

/// The record a registered credential has: counter 4, not backed up.
pub(crate) fn record_of_credential() -> PasskeyRecord {
    PasskeyRecord {
        credential_id: CREDENTIAL_ID.to_owned(),
        public_key: vec![1, 2, 3],
        sign_count: 4,
        transports: vec!["internal".to_owned()],
        aaguid: uuid::Uuid::nil(),
        attestation_type: "none".to_owned(),
        backup: Backup {
            eligible: true,
            status: false,
        },
        uv_initialized: true,
        user_handle: USER_ID.as_bytes().to_vec(),
    }
}

/// The record after a sign-in: counter 5, backed up.
pub(crate) fn record_after_sign_in() -> PasskeyRecord {
    PasskeyRecord {
        sign_count: 5,
        backup: Backup {
            eligible: true,
            status: true,
        },
        ..record_of_credential()
    }
}

/// The credential of the user of the tests.
pub(crate) fn credential() -> PasskeyCredential {
    PasskeyCredential::register(
        "credential-row".to_owned(),
        USER_ID.to_owned(),
        record_of_credential(),
        "Phone",
        start(),
    )
}

/// Keeps the challenges; a claim consumes one, as the real store does.
#[derive(Debug, Default)]
pub(crate) struct MemoryChallenges {
    pub(crate) rows: Mutex<Vec<PasskeyChallenge>>,
    pub(crate) deleted: Mutex<Vec<String>>,
    pub(crate) failing: bool,
    pub(crate) failing_delete: bool,
}

impl MemoryChallenges {
    fn check(&self) -> Result<(), PasskeyStoreError> {
        if self.failing {
            Err(PasskeyStoreError)
        } else {
            Ok(())
        }
    }

    pub(crate) fn only(&self) -> PasskeyChallenge {
        locked(&self.rows)[0].clone()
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
        id: &str,
        purpose: PasskeyPurpose,
        now: SystemTime,
    ) -> Result<Option<PasskeyChallenge>, PasskeyStoreError> {
        self.check()?;
        let mut rows = locked(&self.rows);
        let claimed = rows
            .iter_mut()
            .find(|row| {
                row.id == id && row.purpose == purpose && !row.is_consumed() && !row.is_expired(now)
            })
            .map(|row| {
                row.consumed_at = Some(now);
                row.clone()
            });
        drop(rows);
        Ok(claimed)
    }

    async fn claim_active_for_user(
        &self,
        _id: &str,
        _purpose: PasskeyPurpose,
        _user_id: &str,
        _now: SystemTime,
    ) -> Result<Option<PasskeyChallenge>, PasskeyStoreError> {
        Ok(None)
    }

    async fn delete(&self, id: &str) -> Result<bool, PasskeyStoreError> {
        if self.failing_delete {
            return Err(PasskeyStoreError);
        }
        locked(&self.deleted).push(id.to_owned());
        Ok(true)
    }

    async fn purge_expired(&self, _now: SystemTime) -> Result<u64, PasskeyStoreError> {
        Ok(0)
    }
}

/// A verifier that answers what it is told.
#[derive(Debug)]
pub(crate) struct FakeVerifier {
    pub(crate) options: String,
    pub(crate) start_error: Option<PasskeyError>,
    pub(crate) credential_id: Result<String, PasskeyError>,
    pub(crate) assertion: Result<PasskeyRecord, PasskeyError>,
    pub(crate) started: Mutex<usize>,
    pub(crate) verified: Mutex<Vec<(String, PasskeyRecord)>>,
}

impl Default for FakeVerifier {
    fn default() -> Self {
        Self {
            options: r#"{"challenge":"Y2hhbGxlbmdl","rpId":"localhost","allowCredentials":[]}"#
                .to_owned(),
            start_error: None,
            credential_id: Ok(CREDENTIAL_ID.to_owned()),
            assertion: Ok(record_after_sign_in()),
            started: Mutex::new(0),
            verified: Mutex::default(),
        }
    }
}

impl PasskeyVerifier for FakeVerifier {
    fn challenge_ttl(&self) -> Duration {
        Duration::from_mins(5)
    }

    fn start_registration(
        &self,
        _email: &str,
        _user_id: &str,
        _display_name: &str,
        _existing: &[PasskeyRecord],
    ) -> Result<StartedCeremony, PasskeyError> {
        Err(PasskeyError::Internal)
    }

    fn start_authentication(
        &self,
        existing: &[PasskeyRecord],
    ) -> Result<StartedCeremony, PasskeyError> {
        if let Some(error) = &self.start_error {
            return Err(error.clone());
        }
        if !existing.is_empty() {
            return Err(PasskeyError::Internal);
        }
        {
            let mut started = locked(&self.started);
            *started = started.saturating_add(1);
        }
        Ok(StartedCeremony {
            challenge: "Y2hhbGxlbmdl".to_owned(),
            options: self.options.clone(),
            state: "{}".to_owned(),
        })
    }

    fn credential_id(&self, _credential: &str) -> Result<String, PasskeyError> {
        self.credential_id.clone()
    }

    fn verify_attestation(
        &self,
        _challenge: &PasskeyChallenge,
        _credential: &str,
    ) -> Result<PasskeyRecord, PasskeyError> {
        Err(PasskeyError::Internal)
    }

    fn verify_assertion(
        &self,
        _challenge: &PasskeyChallenge,
        credential: &str,
        stored: &PasskeyRecord,
    ) -> Result<PasskeyRecord, PasskeyError> {
        locked(&self.verified).push((credential.to_owned(), stored.clone()));
        self.assertion.clone()
    }
}

/// Keeps the credentials; a write compares the usage, as the real store does.
#[derive(Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one switch per failing write"
)]
pub(crate) struct MemoryCredentials {
    pub(crate) rows: Mutex<Vec<PasskeyCredential>>,
    pub(crate) failing: bool,
    /// Every write of the usage fails.
    pub(crate) failing_usage: bool,
    /// The store answers `false` to `record_usage`, as if another sign-in won the race.
    pub(crate) lose_race: bool,
}

impl MemoryCredentials {
    fn check(&self) -> Result<(), PasskeyStoreError> {
        if self.failing {
            Err(PasskeyStoreError)
        } else {
            Ok(())
        }
    }

    pub(crate) fn only(&self) -> PasskeyCredential {
        locked(&self.rows)[0].clone()
    }
}

#[async_trait]
impl PasskeyCredentialStore for MemoryCredentials {
    async fn save_if_password(
        &self,
        credential: &PasskeyCredential,
        _expected_password_hash: &str,
    ) -> Result<GuardedSave, PasskeyStoreError> {
        self.save(credential).await.map(|_| GuardedSave::Stored)
    }

    async fn save(&self, credential: &PasskeyCredential) -> Result<bool, PasskeyStoreError> {
        self.check()?;
        locked(&self.rows).push(credential.clone());
        Ok(true)
    }

    async fn record_usage(
        &self,
        credential: &PasskeyCredential,
        expected: PasskeyUsage,
    ) -> Result<bool, PasskeyStoreError> {
        if self.failing_usage {
            return Err(PasskeyStoreError);
        }
        self.check()?;
        if self.lose_race {
            return Ok(false);
        }
        let mut rows = locked(&self.rows);
        let Some(row) = rows
            .iter_mut()
            .find(|row| row.id == credential.id && row.record.usage() == expected)
        else {
            return Ok(false);
        };
        *row = credential.clone();
        drop(rows);
        Ok(true)
    }

    async fn delete(&self, _id: &str) -> Result<bool, PasskeyStoreError> {
        Ok(false)
    }

    async fn delete_by_user_id(&self, _user_id: &str) -> Result<u64, PasskeyStoreError> {
        Ok(0)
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
        _user_id: &str,
    ) -> Result<Vec<PasskeyCredential>, PasskeyStoreError> {
        Ok(Vec::new())
    }

    async fn exists_by_credential_id(
        &self,
        _credential_id: &str,
    ) -> Result<bool, PasskeyStoreError> {
        Ok(false)
    }
}

/// The user of the tests, with two-factor authentication when `two_factor`.
pub(crate) fn user(two_factor: bool) -> UserRecord {
    UserRecord {
        two_factor_enabled: two_factor,
        ..record(USER_ID, EMAIL)
    }
}

/// The parts of a rig that a test replaces.
pub(crate) struct Parts {
    pub(crate) users: InMemoryUsers,
    pub(crate) challenges: MemoryChallenges,
    pub(crate) credentials: MemoryCredentials,
    pub(crate) verifier: FakeVerifier,
    pub(crate) sessions: MemorySessions,
    pub(crate) lockout: CountingLockout,
    pub(crate) issuer: FixedIssuer,
}

impl Default for Parts {
    fn default() -> Self {
        Self {
            users: InMemoryUsers::new().with(user(false)),
            challenges: MemoryChallenges::default(),
            credentials: MemoryCredentials {
                rows: Mutex::new(vec![credential()]),
                ..MemoryCredentials::default()
            },
            verifier: FakeVerifier::default(),
            sessions: MemorySessions::default(),
            lockout: CountingLockout::new(3),
            issuer: FixedIssuer { failing: false },
        }
    }
}

/// Everything a test looks at.
pub(crate) struct Rig {
    pub(crate) handler: PasskeySignInHandler,
    pub(crate) challenges: Arc<MemoryChallenges>,
    pub(crate) credentials: Arc<MemoryCredentials>,
    pub(crate) verifier: Arc<FakeVerifier>,
    pub(crate) sessions: Arc<MemorySessions>,
    pub(crate) audit: Arc<RecordedAudit>,
    pub(crate) clock: Arc<FakeClock>,
}

impl Parts {
    /// The rig over these parts.
    pub(crate) fn rig(self) -> Rig {
        let challenges = Arc::new(self.challenges);
        let credentials = Arc::new(self.credentials);
        let verifier = Arc::new(self.verifier);
        let sessions = Arc::new(self.sessions);
        let audit = Arc::new(RecordedAudit::default());
        let clock = Arc::new(FakeClock::at(start()));
        let handler = PasskeySignInHandler::new(
            PasskeySignInPorts {
                users: Arc::new(self.users),
                challenges: Arc::<MemoryChallenges>::clone(&challenges),
                credentials: Arc::<MemoryCredentials>::clone(&credentials),
                verifier: Arc::<FakeVerifier>::clone(&verifier),
                lockout: Arc::new(self.lockout),
                clock: Arc::<FakeClock>::clone(&clock),
                ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
            },
            SessionPorts {
                sessions: Arc::<MemorySessions>::clone(&sessions),
                access_tokens: Arc::new(self.issuer),
                tokens: Arc::new(FixedTokens),
                hashes: Arc::new(FixedTokens),
                clock: Arc::<FakeClock>::clone(&clock),
                ids: Arc::new(SequenceUuidGenerator::starting_at(500)),
            },
            SETTINGS,
            Arc::<RecordedAudit>::clone(&audit),
        );
        Rig {
            handler,
            challenges,
            credentials,
            verifier,
            sessions,
            audit,
            clock,
        }
    }
}

impl Rig {
    /// Puts a sign-in challenge for `context` into the store.
    pub(crate) fn with_challenge(self, context: ChallengeContext) -> Self {
        locked(&self.challenges.rows).push(
            PasskeyChallenge::issue(
                CHALLENGE_ID.to_owned(),
                PasskeyPurpose::Authentication,
                StartedCeremony {
                    challenge: "Y2hhbGxlbmdl".to_owned(),
                    options: "{}".to_owned(),
                    state: "{}".to_owned(),
                },
                start(),
                Duration::from_mins(5),
            )
            .with_context(context),
        );
        self
    }
}

/// The context of a challenge that the first step made for the user of the tests.
pub(crate) fn context(remember_me: bool) -> ChallengeContext {
    ChallengeContext {
        email: Some(EMAIL.to_owned()),
        user_id: Some(USER_ID.to_owned()),
        remember_me,
        ..ChallengeContext::default()
    }
}

/// A request that completes the sign-in of the challenge of the tests.
pub(crate) fn complete() -> CompletePasskeySignIn {
    CompletePasskeySignIn {
        challenge_id: CHALLENGE_ID.to_owned(),
        credential: serde_json::json!({"id": CREDENTIAL_ID, "response": {}}),
        client: ClientContext {
            ip_address: "203.0.113.7".to_owned(),
            user_agent: "tests".to_owned(),
        },
    }
}
