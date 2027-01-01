use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use shared_domain::{
    AuditEvent, AuditKind, AuditLog, AuditSubject, Command as _, CommandHandler as _, Counter,
    Gauge, Label, Locale, Metrics, Uuid,
};
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::log::LogRecorder;
use test_support::users::{InMemoryUsers, record};
use tokio::sync::Semaphore;
use user_domain::credential::{TokenGenerator, TokenHash};
use user_domain::password_reset::{
    Admission, LimiterUnavailable, PasswordResetIssue, PasswordResetLimiter, PasswordResetStore,
    PasswordResetStoreError,
};

use super::{
    RequestPasswordReset, RequestPasswordResetError, RequestPasswordResetHandler,
    RequestPasswordResetPorts, RequestPasswordResetSettings,
};

const NOW: Duration = Duration::from_secs(1_700_000_000);
const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the store was asked to keep.
#[derive(Debug, Default, Clone)]
struct Kept {
    issues: usize,
    user_id: Option<Uuid>,
    token_hash: String,
    created_at: Option<SystemTime>,
    expires_at: Option<SystemTime>,
    used: bool,
    outbox: Vec<(String, String, String, String)>,
    mails: Vec<(String, String, String, String)>,
    languages: Vec<Locale>,
}

#[derive(Debug)]
struct Store {
    kept: Mutex<Kept>,
    fails: bool,
    /// When set, `issue` waits for a permit before it keeps anything.
    gate: Option<Arc<Semaphore>>,
}

impl Store {
    fn new(fails: bool) -> Arc<Self> {
        Arc::new(Self {
            kept: Mutex::default(),
            fails,
            gate: None,
        })
    }

    fn gated(gate: Arc<Semaphore>) -> Arc<Self> {
        Arc::new(Self {
            kept: Mutex::default(),
            fails: false,
            gate: Some(gate),
        })
    }

    fn kept(&self) -> Kept {
        lock(&self.kept).clone()
    }
}

#[async_trait]
impl PasswordResetStore for Store {
    async fn issue(&self, issue: &PasswordResetIssue) -> Result<(), PasswordResetStoreError> {
        if let Some(gate) = &self.gate {
            gate.acquire().await.unwrap().forget();
        }
        if self.fails {
            return Err(PasswordResetStoreError);
        }
        let mut kept = lock(&self.kept);
        kept.issues = kept.issues.saturating_add(1);
        kept.user_id = Some(issue.token.user_id);
        kept.token_hash.clone_from(&issue.token.token_hash);
        kept.created_at = Some(issue.token.created_at);
        kept.expires_at = Some(issue.token.expires_at);
        kept.used = issue.token.is_used;
        kept.outbox = issue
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
        kept.mails = issue
            .mails
            .iter()
            .map(|mail| {
                (
                    mail.recipient.clone(),
                    mail.variables.get("resetUrl").cloned().unwrap_or_default(),
                    mail.variables
                        .get("tokenValue")
                        .cloned()
                        .unwrap_or_default(),
                    mail.token
                        .as_ref()
                        .map_or_else(String::new, |token| token.hash.clone()),
                )
            })
            .collect();
        kept.languages = issue.mails.iter().map(|mail| mail.locale).collect();
        drop(kept);
        Ok(())
    }
}

#[derive(Debug)]
struct Limiter {
    answer: Result<Admission, LimiterUnavailable>,
    asked: Mutex<Vec<String>>,
}

impl Limiter {
    fn answering(answer: Result<Admission, LimiterUnavailable>) -> Arc<Self> {
        Arc::new(Self {
            answer,
            asked: Mutex::default(),
        })
    }

    fn asked(&self) -> Vec<String> {
        lock(&self.asked).clone()
    }
}

#[async_trait]
impl PasswordResetLimiter for Limiter {
    async fn admit(&self, normalized_email: &str) -> Result<Admission, LimiterUnavailable> {
        lock(&self.asked).push(normalized_email.to_owned());
        self.answer
    }
}

#[derive(Debug)]
struct Tokens {
    generated: Mutex<Vec<usize>>,
}

impl TokenGenerator for Tokens {
    fn generate(&self, byte_length: usize) -> String {
        lock(&self.generated).push(byte_length);
        "ab".repeat(byte_length)
    }

    fn generate_url_safe(&self, byte_length: usize) -> String {
        "ab".repeat(byte_length)
    }
}

#[derive(Debug)]
struct Digests {
    digested: Mutex<Vec<String>>,
}

impl TokenHash for Digests {
    fn digest(&self, token: &str) -> String {
        lock(&self.digested).push(token.to_owned());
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
        lock(&self.0).push(counter);
    }

    fn set(&self, _gauge: Gauge, _value: f64) {}

    fn observe(
        &self,
        _histogram: shared_domain::Histogram,
        _labels: &[(Label, &str)],
        _value: f64,
    ) {
    }
}

#[derive(Debug, Default)]
struct Audited(Mutex<Vec<AuditEvent>>);

impl AuditLog for Audited {
    fn record(&self, event: &AuditEvent) {
        lock(&self.0).push(event.clone());
    }
}

struct Fixture {
    handler: RequestPasswordResetHandler,
    store: Arc<Store>,
    limiter: Arc<Limiter>,
    tokens: Arc<Tokens>,
    digests: Arc<Digests>,
    metrics: Arc<Counting>,
    audit: Arc<Audited>,
}

struct Setup {
    users: InMemoryUsers,
    store_fails: bool,
    gate: Option<Arc<Semaphore>>,
    limiter: Result<Admission, LimiterUnavailable>,
    start: SystemTime,
    max_pending: usize,
}

impl Setup {
    fn new() -> Self {
        Self {
            users: InMemoryUsers::new().with(record(OWNER, "Owner@Example.com")),
            store_fails: false,
            gate: None,
            limiter: Ok(Admission::Allowed),
            start: SystemTime::UNIX_EPOCH.checked_add(NOW).unwrap(),
            max_pending: 8,
        }
    }

    fn build(self) -> Fixture {
        let store = self
            .gate
            .map_or_else(|| Store::new(self.store_fails), Store::gated);
        let limiter = Limiter::answering(self.limiter);
        let tokens = Arc::new(Tokens {
            generated: Mutex::default(),
        });
        let digests = Arc::new(Digests {
            digested: Mutex::default(),
        });
        let metrics = Arc::new(Counting::default());
        let audit = Arc::new(Audited::default());
        let handler = RequestPasswordResetHandler::new(
            RequestPasswordResetPorts {
                users: Arc::new(self.users),
                limiter: Arc::<Limiter>::clone(&limiter),
                store: Arc::<Store>::clone(&store),
                tokens: Arc::<Tokens>::clone(&tokens),
                token_hash: Arc::<Digests>::clone(&digests),
                clock: Arc::new(FakeClock::at(self.start)),
                ids: Arc::new(SequenceUuidGenerator::starting_at(100)),
                metrics: Arc::<Counting>::clone(&metrics),
                audit: Arc::<Audited>::clone(&audit),
            },
            RequestPasswordResetSettings {
                frontend_base_url: "https://app.example.com".to_owned(),
                events_topic: "user.events.v1".to_owned(),
                token_bytes: 32,
                token_lifetime: Duration::from_hours(1),
                max_pending_stores: self.max_pending,
            },
        );
        Fixture {
            handler,
            store,
            limiter,
            tokens,
            digests,
            metrics,
            audit,
        }
    }
}

/// Lets the issue that the handler started in the background run to its end: the doubles never
/// wait for anything but each other, so a few turns of the executor are enough.
async fn settle() {
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
}

#[test]
fn the_command_has_its_bus_name_and_a_trimmed_lower_case_address() {
    assert_eq!(RequestPasswordReset::NAME, "RequestPasswordReset");
    assert_eq!(RequestPasswordReset::new("  A@B.Co ").email, "a@b.co");
}

#[tokio::test]
async fn the_mail_and_its_link_are_in_the_language_of_the_command_and_in_english_without_one() {
    let plain = || RequestPasswordReset::new("owner@example.com");
    for (command, locale, parameter) in [
        (plain(), Locale::En, "&lang=en"),
        (plain().with_locale(Locale::En), Locale::En, "&lang=en"),
        (plain().with_locale(Locale::Uk), Locale::Uk, "&lang=uk"),
    ] {
        let fixture = Setup::new().build();

        fixture.handler.handle(command).await.unwrap();
        settle().await;

        let kept = fixture.store.kept();
        assert_eq!(kept.languages, [locale]);
        assert!(kept.mails[0].1.ends_with(parameter));
    }
}

#[tokio::test]
async fn a_known_address_stores_the_token_the_events_and_the_mail_together() {
    let fixture = Setup::new().build();

    fixture
        .handler
        .handle(RequestPasswordReset::new(" OWNER@example.com"))
        .await
        .unwrap();
    settle().await;

    let kept = fixture.store.kept();
    assert_eq!(kept.issues, 1);
    assert_eq!(kept.user_id, Some(Uuid::parse(OWNER).unwrap()));
    assert_eq!(kept.token_hash, "digest-of-64");
    assert!(!kept.used);
    let created = SystemTime::UNIX_EPOCH.checked_add(NOW).unwrap();
    assert_eq!(kept.created_at, Some(created));
    assert_eq!(kept.expires_at, Some(created + Duration::from_hours(1)));
    let secret = "ab".repeat(32);
    assert_eq!(
        kept.mails,
        vec![(
            "Owner@Example.com".to_owned(),
            format!("https://app.example.com/password-reset?token={secret}&lang=en"),
            secret.clone(),
            "digest-of-64".to_owned()
        )]
    );
    let types: Vec<&str> = kept.outbox.iter().map(|row| row.2.as_str()).collect();
    assert_eq!(
        types,
        vec![
            "user.password_reset_requested",
            "user.password_reset_email_sent"
        ]
    );
    for (topic, key, _kind, payload) in &kept.outbox {
        assert_eq!(topic, "user.events.v1");
        assert_eq!(key, OWNER);
        assert!(payload.contains(&format!("\"userId\":\"{OWNER}\"")));
        assert!(!payload.contains("example.com"));
        assert!(!payload.contains(&secret));
    }
}

#[tokio::test]
async fn a_known_address_is_counted_audited_and_limited_by_its_normalised_form() {
    let fixture = Setup::new().build();

    fixture
        .handler
        .handle(RequestPasswordReset::new("Owner@Example.com"))
        .await
        .unwrap();
    settle().await;

    assert_eq!(fixture.limiter.asked(), vec!["owner@example.com"]);
    assert_eq!(
        *lock(&fixture.metrics.0),
        vec![Counter::PasswordResetRequests]
    );
    let audited = lock(&fixture.audit.0).clone();
    assert_eq!(audited.len(), 1);
    assert_eq!(audited[0].kind, AuditKind::PasswordResetRequested);
    assert_eq!(
        audited[0].subject,
        AuditSubject::User(Uuid::parse(OWNER).unwrap())
    );
}

#[tokio::test]
async fn an_unknown_address_gets_no_token_no_event_no_count_and_the_same_token_work() {
    let fixture = Setup::new().build();

    fixture
        .handler
        .handle(RequestPasswordReset::new("nobody@example.com"))
        .await
        .unwrap();

    assert_eq!(fixture.store.kept().issues, 0);
    assert!(lock(&fixture.metrics.0).is_empty());
    assert!(lock(&fixture.audit.0).is_empty());
    assert_eq!(fixture.limiter.asked(), vec!["nobody@example.com"]);
    assert_eq!(*lock(&fixture.tokens.generated), vec![32]);
    assert_eq!(*lock(&fixture.digests.digested), vec!["ab".repeat(32)]);
}

#[tokio::test]
async fn a_known_address_makes_the_same_token_work_as_an_unknown_one() {
    let known = Setup::new().build();
    let unknown = Setup::new().build();

    known
        .handler
        .handle(RequestPasswordReset::new("owner@example.com"))
        .await
        .unwrap();
    unknown
        .handler
        .handle(RequestPasswordReset::new("nobody@example.com"))
        .await
        .unwrap();
    settle().await;

    assert_eq!(
        *lock(&known.tokens.generated),
        *lock(&unknown.tokens.generated)
    );
    assert_eq!(
        *lock(&known.digests.digested),
        *lock(&unknown.digests.digested)
    );
}

#[tokio::test]
async fn an_address_of_two_accounts_that_differ_in_case_is_treated_as_unknown() {
    let users = InMemoryUsers::new()
        .with(record(OWNER, "Owner@Example.com"))
        .with(record(
            "8be90127-9840-4235-a6da-39b8debfb221",
            "owner@example.com",
        ));
    let fixture = Setup {
        users,
        ..Setup::new()
    }
    .build();

    fixture
        .handler
        .handle(RequestPasswordReset::new("owner@example.com"))
        .await
        .unwrap();
    settle().await;

    assert_eq!(fixture.store.kept().issues, 0);
    assert!(lock(&fixture.metrics.0).is_empty());
    assert_eq!(lock(&fixture.tokens.generated).len(), 1);
}

#[tokio::test]
async fn an_address_over_its_limit_is_refused_before_anything_is_looked_up() {
    let fixture = Setup {
        limiter: Ok(Admission::Limited),
        ..Setup::new()
    }
    .build();

    let error = fixture
        .handler
        .handle(RequestPasswordReset::new("owner@example.com"))
        .await
        .unwrap_err();

    assert_eq!(error, RequestPasswordResetError::RateLimited);
    assert_eq!(fixture.store.kept().issues, 0);
    assert!(lock(&fixture.tokens.generated).is_empty());
    assert!(lock(&fixture.metrics.0).is_empty());
}

#[tokio::test]
async fn a_limiter_that_cannot_answer_fails_the_request() {
    let fixture = Setup {
        limiter: Err(LimiterUnavailable),
        ..Setup::new()
    }
    .build();

    let error = fixture
        .handler
        .handle(RequestPasswordReset::new("owner@example.com"))
        .await
        .unwrap_err();

    assert_eq!(
        error,
        RequestPasswordResetError::Limiter(LimiterUnavailable)
    );
    assert_eq!(fixture.store.kept().issues, 0);
}

#[tokio::test]
async fn an_unavailable_user_store_fails_the_lookup_of_the_address() {
    let fixture = Setup {
        users: InMemoryUsers::failing(),
        ..Setup::new()
    }
    .build();

    let error = fixture
        .handler
        .handle(RequestPasswordReset::new("owner@example.com"))
        .await
        .unwrap_err();

    assert!(matches!(error, RequestPasswordResetError::Users(_)));
    assert!(lock(&fixture.metrics.0).is_empty());
}

#[tokio::test]
async fn a_store_that_fails_is_logged_without_the_address_and_does_not_fail_the_request() {
    let (log, _guard) = LogRecorder::install();
    let fixture = Setup {
        store_fails: true,
        ..Setup::new()
    }
    .build();

    fixture
        .handler
        .handle(RequestPasswordReset::new("owner@example.com"))
        .await
        .unwrap();
    settle().await;

    assert!(lock(&fixture.metrics.0).is_empty());
    assert!(lock(&fixture.audit.0).is_empty());
    let lines = log.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::WARN);
    assert_eq!(
        lines[0].message,
        "a password-reset request could not be stored"
    );
    assert_eq!(
        lines[0].field("error"),
        Some("the password-reset token could not be stored")
    );
    assert!(
        !format!("{:?}", lines[0])
            .to_lowercase()
            .contains("example.com")
    );
}

#[tokio::test]
async fn an_event_that_cannot_be_written_stores_nothing_and_is_logged() {
    let (log, _guard) = LogRecorder::install();
    let before_1970 = SystemTime::UNIX_EPOCH - Duration::from_secs(1);
    let fixture = Setup {
        start: before_1970,
        ..Setup::new()
    }
    .build();

    fixture
        .handler
        .handle(RequestPasswordReset::new("owner@example.com"))
        .await
        .unwrap();
    settle().await;

    assert_eq!(fixture.store.kept().issues, 0);
    assert!(lock(&fixture.metrics.0).is_empty());
    let lines = log.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(
        lines[0].message,
        "a password-reset request could not be stored"
    );
}

#[tokio::test]
async fn a_known_address_is_answered_before_its_token_is_stored_and_is_stored_after() {
    let gate = Arc::new(Semaphore::new(0));
    let fixture = Setup {
        gate: Some(Arc::clone(&gate)),
        ..Setup::new()
    }
    .build();

    let answered = tokio::time::timeout(
        Duration::from_millis(500),
        fixture
            .handler
            .handle(RequestPasswordReset::new("owner@example.com")),
    )
    .await;

    assert!(
        answered
            .expect("the request is answered while the store is busy")
            .is_ok()
    );
    settle().await;
    assert_eq!(fixture.store.kept().issues, 0);
    assert!(lock(&fixture.metrics.0).is_empty());
    gate.add_permits(1);
    settle().await;
    assert_eq!(fixture.store.kept().issues, 1);
    assert_eq!(
        *lock(&fixture.metrics.0),
        vec![Counter::PasswordResetRequests]
    );
    assert_eq!(lock(&fixture.audit.0).len(), 1);
}

#[tokio::test]
async fn a_request_beyond_the_pending_stores_is_answered_the_same_and_dropped() {
    let gate = Arc::new(Semaphore::new(0));
    let fixture = Setup {
        gate: Some(Arc::clone(&gate)),
        max_pending: 1,
        ..Setup::new()
    }
    .build();

    let first = fixture
        .handler
        .handle(RequestPasswordReset::new("owner@example.com"))
        .await;
    let second = fixture
        .handler
        .handle(RequestPasswordReset::new("owner@example.com"))
        .await;
    settle().await;
    gate.add_permits(2);
    settle().await;

    assert!(first.is_ok());
    assert!(second.is_ok());
    assert_eq!(fixture.store.kept().issues, 1);
    let third = fixture
        .handler
        .handle(RequestPasswordReset::new("owner@example.com"))
        .await;
    settle().await;
    assert!(third.is_ok());
    assert_eq!(fixture.store.kept().issues, 2);
}

#[tokio::test]
async fn a_drain_waits_for_the_pending_store_and_no_store_starts_after_it() {
    let gate = Arc::new(Semaphore::new(0));
    let fixture = Setup {
        gate: Some(Arc::clone(&gate)),
        ..Setup::new()
    }
    .build();
    fixture
        .handler
        .handle(RequestPasswordReset::new("owner@example.com"))
        .await
        .unwrap();
    let pending = fixture.handler.pending_stores();
    let draining = tokio::spawn({
        let pending = pending.clone();
        async move { pending.drain().await }
    });
    settle().await;
    assert!(!draining.is_finished(), "the store is still waiting");

    gate.add_permits(2);
    draining.await.unwrap();

    assert_eq!(fixture.store.kept().issues, 1);
    let late = fixture
        .handler
        .handle(RequestPasswordReset::new("owner@example.com"))
        .await;
    settle().await;
    assert!(late.is_ok());
    assert_eq!(fixture.store.kept().issues, 1);
    // A second drain has nothing to wait for.
    pending.drain().await;
}
