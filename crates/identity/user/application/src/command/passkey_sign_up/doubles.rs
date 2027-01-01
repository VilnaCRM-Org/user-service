//! Doubles of the ports of the passkey sign-up, and a handler assembled from them.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use shared_domain::{Counter, Label, Locale, Metrics, Uuid};
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::InMemoryUsers;
use user_domain::confirmation::Registration;
use user_domain::passkey::ChallengeContext;
use user_domain::passkey::{
    Backup, PasskeyChallenge, PasskeyChallengeStore, PasskeyError, PasskeyPurpose, PasskeyRecord,
    PasskeySignUp, PasskeySignUpStore, PasskeySignUpStoreError, PasskeyStoreError, PasskeyVerifier,
    StartedCeremony,
};
use user_domain::session::ClientContext;

use super::{
    CompletePasskeySignUp, PasskeySignUpHandler, PasskeySignUpPorts, PasskeySignUpSettings,
};
use crate::command::sign_in::doubles::{
    FixedIssuer, FixedTokens, MemorySessions, PlainHasher, RecordedAudit, SETTINGS,
};
use crate::command::sign_in::session::SessionPorts;

/// The identifier of the user the options were made for.
pub(crate) const USER_ID: &str = "00000000-0000-0000-0000-000000000002";
/// The identifier of the challenge of the tests.
pub(crate) const CHALLENGE_ID: &str = "challenge-1";
/// The credential id of the attestation of the tests.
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

/// Keeps the challenges; a claim consumes one, as the real store does.
#[derive(Debug, Default)]
pub(crate) struct MemoryChallenges {
    pub(crate) rows: Mutex<Vec<PasskeyChallenge>>,
    pub(crate) failing: bool,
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

    async fn delete(&self, _id: &str) -> Result<bool, PasskeyStoreError> {
        Ok(false)
    }

    async fn purge_expired(&self, _now: SystemTime) -> Result<u64, PasskeyStoreError> {
        Ok(0)
    }
}

/// What a double verifier was asked to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StartedWith {
    pub(crate) email: String,
    pub(crate) user_id: String,
    pub(crate) display_name: String,
    pub(crate) existing: usize,
}

/// A verifier that answers what it is told.
#[derive(Debug)]
pub(crate) struct FakeVerifier {
    pub(crate) options: String,
    pub(crate) start_error: Option<PasskeyError>,
    pub(crate) attestation: Result<PasskeyRecord, PasskeyError>,
    pub(crate) started: Mutex<Vec<StartedWith>>,
    pub(crate) verified: Mutex<Vec<String>>,
}

impl Default for FakeVerifier {
    fn default() -> Self {
        Self {
            options: r#"{"challenge":"Y2hhbGxlbmdl","rp":{"id":"localhost"}}"#.to_owned(),
            start_error: None,
            attestation: Ok(record()),
            started: Mutex::default(),
            verified: Mutex::default(),
        }
    }
}

/// The record a verified attestation leaves.
pub(crate) fn record() -> PasskeyRecord {
    PasskeyRecord {
        credential_id: CREDENTIAL_ID.to_owned(),
        public_key: vec![1, 2, 3],
        sign_count: 0,
        transports: vec!["internal".to_owned()],
        aaguid: uuid::Uuid::nil(),
        attestation_type: "none".to_owned(),
        backup: Backup {
            eligible: false,
            status: false,
        },
        uv_initialized: true,
        user_handle: USER_ID.as_bytes().to_vec(),
    }
}

impl PasskeyVerifier for FakeVerifier {
    fn challenge_ttl(&self) -> Duration {
        Duration::from_mins(5)
    }

    fn start_registration(
        &self,
        email: &str,
        user_id: &str,
        display_name: &str,
        existing: &[PasskeyRecord],
    ) -> Result<StartedCeremony, PasskeyError> {
        if let Some(error) = &self.start_error {
            return Err(error.clone());
        }
        locked(&self.started).push(StartedWith {
            email: email.to_owned(),
            user_id: user_id.to_owned(),
            display_name: display_name.to_owned(),
            existing: existing.len(),
        });
        Ok(StartedCeremony {
            challenge: "Y2hhbGxlbmdl".to_owned(),
            options: self.options.clone(),
            state: "{}".to_owned(),
        })
    }

    fn start_authentication(
        &self,
        _existing: &[PasskeyRecord],
    ) -> Result<StartedCeremony, PasskeyError> {
        Err(PasskeyError::Internal)
    }

    fn credential_id(&self, _credential: &str) -> Result<String, PasskeyError> {
        Ok(CREDENTIAL_ID.to_owned())
    }

    fn verify_attestation(
        &self,
        _challenge: &PasskeyChallenge,
        credential: &str,
    ) -> Result<PasskeyRecord, PasskeyError> {
        locked(&self.verified).push(credential.to_owned());
        self.attestation.clone()
    }

    fn verify_assertion(
        &self,
        _challenge: &PasskeyChallenge,
        _credential: &str,
        _stored: &PasskeyRecord,
    ) -> Result<PasskeyRecord, PasskeyError> {
        Err(PasskeyError::Internal)
    }
}

/// What the store was asked to keep.
#[derive(Debug, Clone, Default)]
pub(crate) struct Kept {
    pub(crate) email: String,
    pub(crate) user_id: Option<Uuid>,
    pub(crate) hash: String,
    pub(crate) confirmed: bool,
    /// `(has_password, is_password_known)`.
    pub(crate) password: (bool, bool),
    pub(crate) token_hash: String,
    pub(crate) token_email: String,
    pub(crate) token_expires_at: Option<SystemTime>,
    pub(crate) mails: Vec<(String, String, String)>,
    pub(crate) languages: Vec<Locale>,
    pub(crate) outbox: Vec<(String, String, String)>,
    pub(crate) credential_id: String,
    pub(crate) credential_user: String,
    pub(crate) label: String,
    pub(crate) record_user_handle: Vec<u8>,
    pub(crate) challenge_id: String,
    pub(crate) session_id: String,
    pub(crate) session_user: String,
    pub(crate) session_remember_me: bool,
    pub(crate) session_created_at: Option<SystemTime>,
    pub(crate) session_expires_at: Option<SystemTime>,
    pub(crate) session_client: Option<(String, String)>,
    pub(crate) refresh_session: String,
    pub(crate) refresh_hash: String,
    pub(crate) refresh_expires_at: Option<SystemTime>,
    pub(crate) calls: usize,
}

/// Keeps the sign-up it was given, or refuses it.
#[derive(Debug)]
pub(crate) struct MemorySignUps {
    pub(crate) kept: Mutex<Kept>,
    pub(crate) answer: Result<(), PasskeySignUpStoreError>,
}

impl MemorySignUps {
    pub(crate) fn kept(&self) -> Kept {
        locked(&self.kept).clone()
    }
}

fn describe(registration: &Registration) -> Kept {
    let user = &registration.user;
    Kept {
        email: user.email().to_owned(),
        user_id: Some(user.id()),
        hash: user.password_hash().to_owned(),
        confirmed: user.is_confirmed(),
        password: (user.has_password(), user.is_password_known()),
        token_hash: registration.token.token_hash.clone(),
        token_email: registration.token.email.clone(),
        token_expires_at: Some(registration.token.expires_at),
        mails: registration
            .mails
            .iter()
            .map(|mail| {
                (
                    mail.recipient.clone(),
                    mail.variables
                        .get("confirmationUrl")
                        .cloned()
                        .unwrap_or_default(),
                    mail.token
                        .as_ref()
                        .map_or_else(String::new, |token| token.hash.clone()),
                )
            })
            .collect(),
        languages: registration.mails.iter().map(|mail| mail.locale).collect(),
        outbox: registration
            .outbox
            .iter()
            .map(|message| {
                (
                    message.topic.clone(),
                    message.key.clone(),
                    message.event_type.clone(),
                )
            })
            .collect(),
        ..Kept::default()
    }
}

#[async_trait]
impl PasskeySignUpStore for MemorySignUps {
    async fn complete(&self, sign_up: &PasskeySignUp) -> Result<(), PasskeySignUpStoreError> {
        self.answer?;
        let mut kept = describe(&sign_up.registration);
        kept.credential_id
            .clone_from(&sign_up.credential.record.credential_id);
        kept.credential_user.clone_from(&sign_up.credential.user_id);
        kept.label.clone_from(&sign_up.credential.label);
        kept.record_user_handle
            .clone_from(&sign_up.credential.record.user_handle);
        kept.challenge_id.clone_from(&sign_up.challenge_id);
        kept.session_id.clone_from(&sign_up.session.id);
        kept.session_user.clone_from(&sign_up.session.user_id);
        kept.session_remember_me = sign_up.session.remember_me;
        kept.session_created_at = Some(sign_up.session.created_at);
        kept.session_expires_at = Some(sign_up.session.expires_at);
        kept.session_client = Some((
            sign_up.session.ip_address.clone(),
            sign_up.session.user_agent.clone(),
        ));
        kept.refresh_session
            .clone_from(&sign_up.refresh_token.session_id);
        kept.refresh_hash
            .clone_from(&sign_up.refresh_token.token_hash);
        kept.refresh_expires_at = Some(sign_up.refresh_token.expires_at);
        let mut stored = locked(&self.kept);
        kept.calls = stored.calls.saturating_add(1);
        *stored = kept;
        drop(stored);
        Ok(())
    }
}

/// Counts what is incremented.
#[derive(Debug, Default)]
pub(crate) struct Counting(pub(crate) Mutex<Vec<Counter>>);

impl Metrics for Counting {
    fn increment(&self, counter: Counter, _labels: &[(Label, &str)]) {
        locked(&self.0).push(counter);
    }

    fn set(&self, _gauge: shared_domain::Gauge, _value: f64) {}

    fn observe(
        &self,
        _histogram: shared_domain::Histogram,
        _labels: &[(Label, &str)],
        _value: f64,
    ) {
    }
}

/// The parts of a rig that a test replaces.
pub(crate) struct Parts {
    pub(crate) users: InMemoryUsers,
    pub(crate) challenges: MemoryChallenges,
    pub(crate) verifier: FakeVerifier,
    pub(crate) answer: Result<(), PasskeySignUpStoreError>,
    pub(crate) hasher: PlainHasher,
    pub(crate) issuer: FixedIssuer,
    pub(crate) start: SystemTime,
}

impl Default for Parts {
    fn default() -> Self {
        Self {
            users: InMemoryUsers::new(),
            challenges: MemoryChallenges::default(),
            verifier: FakeVerifier::default(),
            answer: Ok(()),
            hasher: PlainHasher { failing: false },
            issuer: FixedIssuer { failing: false },
            start: start(),
        }
    }
}

/// Everything a test looks at.
pub(crate) struct Rig {
    pub(crate) handler: PasskeySignUpHandler,
    pub(crate) challenges: Arc<MemoryChallenges>,
    pub(crate) verifier: Arc<FakeVerifier>,
    pub(crate) store: Arc<MemorySignUps>,
    pub(crate) audit: Arc<RecordedAudit>,
    pub(crate) metrics: Arc<Counting>,
    pub(crate) clock: Arc<FakeClock>,
}

impl Parts {
    /// The rig over these parts.
    pub(crate) fn rig(self) -> Rig {
        let challenges = Arc::new(self.challenges);
        let verifier = Arc::new(self.verifier);
        let store = Arc::new(MemorySignUps {
            kept: Mutex::default(),
            answer: self.answer,
        });
        let audit = Arc::new(RecordedAudit::default());
        let metrics = Arc::new(Counting::default());
        let clock = Arc::new(FakeClock::at(self.start));
        let handler = PasskeySignUpHandler::new(
            PasskeySignUpPorts {
                users: Arc::new(self.users),
                challenges: Arc::<MemoryChallenges>::clone(&challenges),
                verifier: Arc::<FakeVerifier>::clone(&verifier),
                store: Arc::<MemorySignUps>::clone(&store),
                hasher: Arc::new(self.hasher),
                tokens: Arc::new(FixedTokens),
                token_hash: Arc::new(FixedTokens),
                clock: Arc::<FakeClock>::clone(&clock),
                ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
                metrics: Arc::<Counting>::clone(&metrics),
            },
            SessionPorts {
                sessions: Arc::new(MemorySessions::default()),
                access_tokens: Arc::new(self.issuer),
                tokens: Arc::new(FixedTokens),
                hashes: Arc::new(FixedTokens),
                clock: Arc::<FakeClock>::clone(&clock),
                ids: Arc::new(SequenceUuidGenerator::starting_at(500)),
            },
            SETTINGS,
            PasskeySignUpSettings {
                frontend_base_url: "https://app.example.com".to_owned(),
                events_topic: "user.events.v1".to_owned(),
            },
            Arc::<RecordedAudit>::clone(&audit),
        );
        Rig {
            handler,
            challenges,
            verifier,
            store,
            audit,
            metrics,
            clock,
        }
    }
}

impl Rig {
    /// A sign-up challenge of the tests, issued at the start of the clock, valid for five minutes.
    pub(crate) fn sign_up_challenge(context: ChallengeContext) -> PasskeyChallenge {
        PasskeyChallenge::issue(
            CHALLENGE_ID.to_owned(),
            PasskeyPurpose::SignUp,
            StartedCeremony {
                challenge: "Y2hhbGxlbmdl".to_owned(),
                options: "{}".to_owned(),
                state: "{}".to_owned(),
            },
            start(),
            Duration::from_mins(5),
        )
        .with_context(context)
    }

    /// Puts a sign-up challenge with `context` into the store.
    pub(crate) fn with_challenge(self, context: ChallengeContext) -> Self {
        locked(&self.challenges.rows).push(Self::sign_up_challenge(context));
        self
    }
}

/// The context of a challenge that the first step made.
pub(crate) fn context() -> ChallengeContext {
    ChallengeContext {
        email: Some("ann@example.com".to_owned()),
        initials: Some("Ann Lee".to_owned()),
        display_name: Some("Ann".to_owned()),
        user_id: Some(USER_ID.to_owned()),
        remember_me: false,
    }
}

/// A request that completes the sign-up of the challenge of the tests.
pub(crate) fn complete(remember_me: bool, label: &str) -> CompletePasskeySignUp {
    CompletePasskeySignUp {
        challenge_id: CHALLENGE_ID.to_owned(),
        credential: serde_json::json!({"id": CREDENTIAL_ID, "response": {}}),
        label: label.to_owned(),
        remember_me,
        client: ClientContext {
            ip_address: "203.0.113.7".to_owned(),
            user_agent: "tests".to_owned(),
        },
        locale: Locale::En,
    }
}
