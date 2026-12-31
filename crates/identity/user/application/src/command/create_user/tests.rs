use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use shared_domain::{Command as _, CommandHandler as _, Counter, Label, Locale, Metrics, Uuid};
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::{InMemoryUsers, record};
use user_domain::confirmation::{
    MailLimitScope, MailedWriteError, Registration, RegistrationStore, SignupMailLimitReached,
};
use user_domain::credential::{HashingFailed, PasswordHasher, TokenGenerator, TokenHash};
use user_domain::user::{Initials, Password, PrivacyConsent, UserRepositoryError};

use super::{CreateUser, CreateUserError, CreateUserHandler, CreateUserPorts, CreateUserSettings};

const NOW: Duration = Duration::from_secs(1_700_000_000);

/// What the store was asked to keep.
#[derive(Debug, Default, Clone)]
struct Kept {
    user_id: Option<Uuid>,
    email: String,
    hash: String,
    confirmed: bool,
    token_hash: String,
    token_email: String,
    times_sent: u32,
    outbox: Vec<(String, String, String, String)>,
    mails: Vec<(String, String, String)>,
    languages: Vec<Locale>,
    registrations: usize,
    consent: Option<PrivacyConsent>,
}

#[derive(Debug)]
struct Store {
    kept: Mutex<Kept>,
    answer: Result<(), MailedWriteError>,
}

impl Store {
    fn accepting() -> Arc<Self> {
        Arc::new(Self {
            kept: Mutex::default(),
            answer: Ok(()),
        })
    }

    fn answering<E: Into<MailedWriteError>>(error: E) -> Arc<Self> {
        Arc::new(Self {
            kept: Mutex::default(),
            answer: Err(error.into()),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn kept(&self) -> Kept {
        self.lock().clone()
    }
}

#[async_trait]
impl RegistrationStore for Store {
    async fn register(&self, registration: &Registration) -> Result<(), MailedWriteError> {
        self.answer.clone()?;
        let mut kept = self.lock();
        kept.registrations = kept.registrations.saturating_add(1);
        kept.consent.clone_from(&registration.consent);
        kept.user_id = Some(registration.user.id());
        kept.email = registration.user.email().to_owned();
        kept.hash = registration.user.password_hash().to_owned();
        kept.confirmed = registration.user.is_confirmed();
        kept.token_hash.clone_from(&registration.token.token_hash);
        kept.token_email.clone_from(&registration.token.email);
        kept.times_sent = registration.token.times_sent;
        kept.outbox = registration
            .outbox
            .iter()
            .map(|message| {
                (
                    message.topic.clone(),
                    message.key.clone(),
                    message.event_type.clone(),
                    message.payload.clone(),
                )
            })
            .collect();
        kept.mails = registration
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
            .collect();
        kept.languages = registration.mails.iter().map(|mail| mail.locale).collect();
        drop(kept);
        Ok(())
    }

    async fn register_all(&self, registrations: &[Registration]) -> Result<(), MailedWriteError> {
        for registration in registrations {
            self.register(registration).await?;
        }
        Ok(())
    }
}

#[derive(Debug)]
struct Hasher {
    fails: bool,
}

#[async_trait]
impl PasswordHasher for Hasher {
    async fn hash(&self, plain_password: &str) -> Result<String, HashingFailed> {
        if self.fails {
            Err(HashingFailed {
                reason: "no".to_owned(),
            })
        } else {
            Ok(format!("hashed:{plain_password}"))
        }
    }

    async fn verify(&self, hash: &str, plain_password: &str) -> Result<bool, HashingFailed> {
        Ok(hash == format!("hashed:{plain_password}"))
    }

    fn needs_rehash(&self, _hash: &str) -> bool {
        false
    }
}

#[derive(Debug)]
struct Tokens;

impl TokenGenerator for Tokens {
    fn generate(&self, byte_length: usize) -> String {
        "ab".repeat(byte_length)
    }

    fn generate_url_safe(&self, byte_length: usize) -> String {
        "ab".repeat(byte_length)
    }
}

impl TokenHash for Tokens {
    fn digest(&self, token: &str) -> String {
        format!("digest-of-{}", token.len())
    }

    fn matches(&self, candidate: &str, stored_hash: &str) -> bool {
        self.digest(candidate) == stored_hash
    }
}

#[derive(Debug, Default)]
struct Counting(Mutex<Vec<Counter>>);

impl Metrics for Counting {
    fn increment(&self, counter: Counter, labels: &[(Label, &str)]) {
        assert_eq!(labels.len(), 0);
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(counter);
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

struct Fixture {
    handler: CreateUserHandler,
    store: Arc<Store>,
    metrics: Arc<Counting>,
}

fn fixture(users: InMemoryUsers, store: Arc<Store>, hasher: bool, start: SystemTime) -> Fixture {
    let metrics = Arc::new(Counting::default());
    let handler = CreateUserHandler::new(
        CreateUserPorts {
            users: Arc::new(users),
            registrations: Arc::<Store>::clone(&store),
            hasher: Arc::new(Hasher { fails: !hasher }),
            tokens: Arc::new(Tokens),
            token_hash: Arc::new(Tokens),
            clock: Arc::new(FakeClock::at(start)),
            ids: Arc::new(SequenceUuidGenerator::starting_at(100)),
            metrics: Arc::<Counting>::clone(&metrics),
        },
        CreateUserSettings {
            frontend_base_url: "https://app.example.com".to_owned(),
            events_topic: "user.events.v1".to_owned(),
            privacy_versions: vec!["2026-06-01".to_owned(), "2026-12-01".to_owned()],
        },
    );
    Fixture {
        handler,
        store,
        metrics,
    }
}

fn working() -> Fixture {
    fixture(
        InMemoryUsers::new(),
        Store::accepting(),
        true,
        SystemTime::UNIX_EPOCH.checked_add(NOW).unwrap(),
    )
}

fn command(email: &str) -> CreateUser {
    CreateUser::new(
        Uuid::parse("00000000-0000-0000-0000-000000000001").unwrap(),
        email,
        Initials::parse("Ann Lee").unwrap(),
        Password::parse("passWORD1").unwrap(),
    )
}

#[test]
fn the_command_has_its_bus_name_and_a_normalised_address() {
    assert_eq!(CreateUser::NAME, "CreateUser");
    assert_eq!(command("  A@B.Co ").email, "a@b.co");
}

#[test]
fn the_view_of_a_new_account_is_unconfirmed_with_a_password() {
    let view = command("a@b.co").view();
    assert_eq!(view.id, "00000000-0000-0000-0000-000000000001");
    assert_eq!(view.email, "a@b.co");
    assert_eq!(view.initials, "Ann Lee");
    assert!(!view.confirmed);
    assert!(view.has_password);
    assert_eq!(view.pending_email, None);
    assert_eq!(view.two_factor_enabled, None);
    assert_eq!(view.avatar_url, None);
}

#[tokio::test]
async fn a_registration_stores_the_account_the_token_the_event_and_the_mail_together() {
    let fixture = working();

    fixture.handler.handle(command(" A@B.Co")).await.unwrap();

    let kept = fixture.store.kept();
    assert_eq!(kept.registrations, 1);
    assert_eq!(kept.email, "a@b.co");
    assert_eq!(kept.hash, "hashed:passWORD1");
    assert!(!kept.confirmed);
    assert_eq!(kept.token_hash, "digest-of-64");
    assert_eq!(kept.token_email, "a@b.co");
    assert_eq!(kept.times_sent, 1);
    let secret = "ab".repeat(32);
    assert_eq!(
        kept.mails,
        vec![(
            "a@b.co".to_owned(),
            format!("https://app.example.com/confirm-email?token={secret}&lang=en"),
            "digest-of-64".to_owned()
        )]
    );
    let [(topic, key, kind, payload)] = kept.outbox.as_slice() else {
        panic!("one event is expected");
    };
    assert_eq!(topic, "user.events.v1");
    assert_eq!(key, "00000000-0000-0000-0000-000000000001");
    assert_eq!(kind, "user.registered");
    assert!(payload.contains("\"userId\":\"00000000-0000-0000-0000-000000000001\""));
    assert!(!payload.contains("a@b.co"));
    assert!(!payload.contains(&secret));
    assert_ne!(kept.hash, "");
    assert_eq!(
        *fixture.metrics.0.lock().unwrap(),
        vec![Counter::UsersRegistered]
    );
}

#[tokio::test]
async fn the_mail_and_its_link_are_in_the_language_of_the_command_and_in_english_without_one() {
    for (command, locale, parameter) in [
        (command("a@b.co"), Locale::En, "&lang=en"),
        (
            command("a@b.co").with_locale(Locale::En),
            Locale::En,
            "&lang=en",
        ),
        (
            command("a@b.co").with_locale(Locale::Uk),
            Locale::Uk,
            "&lang=uk",
        ),
    ] {
        let fixture = working();

        fixture.handler.handle(command).await.unwrap();

        let kept = fixture.store.kept();
        assert_eq!(kept.languages, [locale]);
        assert!(kept.mails[0].1.ends_with(parameter));
    }
}

#[tokio::test]
async fn an_address_in_another_case_is_a_duplicate_and_nothing_is_stored() {
    let users = InMemoryUsers::new().with(record(
        "8be90127-9840-4235-a6da-39b8debfb220",
        "Taken@Example.com",
    ));
    let fixture = fixture(
        users,
        Store::accepting(),
        true,
        SystemTime::UNIX_EPOCH.checked_add(NOW).unwrap(),
    );

    let error = fixture
        .handler
        .handle(command("taken@example.com"))
        .await
        .unwrap_err();

    assert_eq!(
        error,
        CreateUserError::DuplicateEmail {
            email: "taken@example.com".to_owned()
        }
    );
    assert_eq!(fixture.store.kept().registrations, 0);
    assert!(fixture.metrics.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_address_taken_meanwhile_is_a_duplicate_and_is_not_counted() {
    let store = Store::answering(UserRepositoryError::DuplicateEmail {
        email: "a@b.co".to_owned(),
    });
    let fixture = fixture(
        InMemoryUsers::new(),
        store,
        true,
        SystemTime::UNIX_EPOCH.checked_add(NOW).unwrap(),
    );

    let error = fixture.handler.handle(command("a@b.co")).await.unwrap_err();

    assert_eq!(
        error,
        CreateUserError::DuplicateEmail {
            email: "a@b.co".to_owned()
        }
    );
    assert!(fixture.metrics.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_store_that_fails_fails_the_registration_without_counting_it() {
    let store = Store::answering(UserRepositoryError::Unavailable);
    let fixture = fixture(
        InMemoryUsers::new(),
        store,
        true,
        SystemTime::UNIX_EPOCH.checked_add(NOW).unwrap(),
    );

    let error = fixture.handler.handle(command("a@b.co")).await.unwrap_err();

    assert_eq!(
        error,
        CreateUserError::Store(UserRepositoryError::Unavailable)
    );
    assert!(fixture.metrics.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_unavailable_user_store_fails_the_lookup_of_the_address() {
    let fixture = fixture(
        InMemoryUsers::failing(),
        Store::accepting(),
        true,
        SystemTime::UNIX_EPOCH.checked_add(NOW).unwrap(),
    );

    let error = fixture.handler.handle(command("a@b.co")).await.unwrap_err();

    assert_eq!(
        error,
        CreateUserError::Store(UserRepositoryError::Unavailable)
    );
    assert_eq!(fixture.store.kept().registrations, 0);
}

#[tokio::test]
async fn a_password_that_cannot_be_hashed_stores_nothing() {
    let fixture = fixture(
        InMemoryUsers::new(),
        Store::accepting(),
        false,
        SystemTime::UNIX_EPOCH.checked_add(NOW).unwrap(),
    );

    let error = fixture.handler.handle(command("a@b.co")).await.unwrap_err();

    assert!(matches!(error, CreateUserError::Hashing(_)));
    assert_eq!(fixture.store.kept().registrations, 0);
}

#[tokio::test]
async fn an_event_that_cannot_be_written_stores_nothing() {
    let before_1970 = SystemTime::UNIX_EPOCH - Duration::from_secs(1);
    let fixture = fixture(InMemoryUsers::new(), Store::accepting(), true, before_1970);

    let error = fixture.handler.handle(command("a@b.co")).await.unwrap_err();

    assert!(matches!(error, CreateUserError::Event(_)));
    assert_eq!(fixture.store.kept().registrations, 0);
    assert!(fixture.metrics.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_accepted_privacy_version_is_stored_with_the_time_of_the_service() {
    let fixture = working();

    fixture
        .handler
        .handle(command("a@b.co").with_accepted_privacy_version(Some("2026-12-01".to_owned())))
        .await
        .unwrap();

    let kept = fixture.store.kept();
    let consent = kept.consent.unwrap();
    assert_eq!(consent.version, "2026-12-01");
    assert_eq!(
        consent.accepted_at,
        SystemTime::UNIX_EPOCH.checked_add(NOW).unwrap()
    );
    let [(_topic, _key, _kind, payload)] = kept.outbox.as_slice() else {
        panic!("one event is expected");
    };
    assert!(!payload.contains("2026-12-01"));
}

#[tokio::test]
async fn a_registration_without_a_privacy_version_stores_no_consent() {
    let fixture = working();

    fixture.handler.handle(command("a@b.co")).await.unwrap();

    assert_eq!(fixture.store.kept().consent, None);
}

#[tokio::test]
async fn an_unknown_privacy_version_is_refused_and_nothing_is_stored() {
    let fixture = working();

    let error = fixture
        .handler
        .handle(command("a@b.co").with_accepted_privacy_version(Some("2020-01-01".to_owned())))
        .await
        .unwrap_err();

    assert_eq!(error, CreateUserError::UnknownPrivacyVersion);
    assert_eq!(fixture.store.kept().registrations, 0);
}

#[tokio::test]
async fn a_used_up_day_is_reported_and_not_counted_as_a_registration() {
    let reached = SignupMailLimitReached {
        scope: MailLimitScope::Everyone,
        retry_after: Duration::from_hours(2),
    };
    let fixture = fixture(
        InMemoryUsers::new(),
        Store::answering(reached),
        true,
        SystemTime::UNIX_EPOCH.checked_add(NOW).unwrap(),
    );

    let error = fixture.handler.handle(command("a@b.co")).await.unwrap_err();

    assert_eq!(error, CreateUserError::MailLimit(reached));
    assert!(fixture.metrics.0.lock().unwrap().is_empty());
}
