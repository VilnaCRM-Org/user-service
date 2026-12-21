use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use shared_application::mail::{
    CurrencyCheck, CurrencyError, MailRelay, MailRelayPorts, MailRelaySettings, Outcome,
    TokenReference,
};
use shared_domain::Clock;
use shared_domain::i18n::Locale;
use shared_domain::port::mail::{
    DeliveryKey, LeaseTerms, MailDeliveryStore as _, MailIntent, MailTemplate, TokenKind,
};
use shared_domain::port::messaging::Heartbeat;
use shared_domain::value_object::uuid::Uuid;
use shared_infrastructure::clock::SystemClock;
use shared_infrastructure::i18n::CatalogueTranslator;
use shared_infrastructure::mail::{
    MailOutbox, PayloadCipher, PgMailDeliveryStore, SmtpEncryption, SmtpSettings, SmtpTransport,
    TemplateRenderer,
};
use shared_infrastructure::persistence::{MIGRATOR, UnitOfWork};
use sqlx::PgPool;
use test_support::clock::FakeClock;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

const LEASE: Duration = Duration::from_secs(60);
/// Just past the lease.
const PAST_LEASE: Duration = Duration::from_secs(61);
const TERMS: LeaseTerms = LeaseTerms {
    lease: LEASE,
    max_attempts: 3,
};

fn intent(number: u128, role: &str, token: bool) -> MailIntent {
    MailIntent {
        key: DeliveryKey {
            event_id: Uuid::from_uuid(uuid::Uuid::from_u128(number)),
            event_type: "UserRegistered".to_owned(),
            subscriber: "confirmation".to_owned(),
            role: role.to_owned(),
        },
        recipient: format!("user{number}@example.com"),
        locale: Locale::En,
        template: MailTemplate::EmailConfirmation,
        subject_key: "email.confirm.subject".to_owned(),
        text_key: "email.confirm.text".to_owned(),
        variables: BTreeMap::from([(
            "confirmationUrl".to_owned(),
            "https://app.example/confirm-email?token=SECRET-RAW-TOKEN".to_owned(),
        )]),
        token: token.then(|| TokenReference {
            kind: TokenKind::Confirmation,
            hash: format!("{number:064x}"),
        }),
    }
}

fn cipher() -> Arc<PayloadCipher> {
    Arc::new(PayloadCipher::new("integration-test-key"))
}

fn clock() -> Arc<FakeClock> {
    Arc::new(FakeClock::at(
        UNIX_EPOCH
            .checked_add(Duration::from_hours(498_514))
            .unwrap(),
    ))
}

fn store(pool: &PgPool, clock: &Arc<FakeClock>) -> PgMailDeliveryStore {
    let clock: Arc<dyn Clock> = Arc::<FakeClock>::clone(clock);
    PgMailDeliveryStore::new(pool.clone(), clock, cipher())
}

async fn write(pool: &PgPool, clock: &FakeClock, intents: &[MailIntent]) {
    let mut work = UnitOfWork::begin(pool).await.unwrap();
    MailOutbox::new(cipher(), "example.com")
        .append(work.connection(), intents, "user-1", clock.now())
        .await
        .unwrap();
    work.commit().await.unwrap();
}

async fn status_of(pool: &PgPool, number: u128) -> (String, Option<String>) {
    sqlx::query_as("SELECT status, failure_reason FROM mail_deliveries WHERE event_id = $1")
        .bind(uuid::Uuid::from_u128(number))
        .fetch_one(pool)
        .await
        .unwrap()
}

#[derive(Debug)]
struct Currency(Result<bool, CurrencyError>);

#[async_trait::async_trait]
impl CurrencyCheck for Currency {
    async fn is_current(&self, _token: &TokenReference) -> Result<bool, CurrencyError> {
        self.0
    }
}

fn smtp() -> Arc<SmtpTransport> {
    #[expect(
        clippy::disallowed_methods,
        reason = "the test stack is described by the environment"
    )]
    fn env(name: &str) -> String {
        std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set; run through `make`"))
    }
    Arc::new(
        SmtpTransport::new(
            &SmtpSettings {
                host: env("SMTP_HOST"),
                port: env("SMTP_PORT").parse().unwrap(),
                username: String::new(),
                password: String::new(),
                encryption: SmtpEncryption::None,
                timeout: Duration::from_secs(10),
                sender: "VilnaCRM <noreply@example.com>".to_owned(),
            },
            Arc::new(SystemClock),
        )
        .unwrap(),
    )
}

fn relay(
    store: PgMailDeliveryStore,
    currency: Result<bool, CurrencyError>,
    transport: Arc<SmtpTransport>,
) -> MailRelay {
    #[derive(Debug)]
    struct Beat;
    impl Heartbeat for Beat {
        fn beat(&self) {}
    }
    MailRelay::new(
        MailRelayPorts {
            store: Arc::new(store),
            currency: Arc::new(Currency(currency)),
            renderer: Arc::new(
                TemplateRenderer::new(Arc::new(CatalogueTranslator::embedded().unwrap())).unwrap(),
            ),
            transport,
            heartbeat: Arc::new(Beat),
        },
        MailRelaySettings {
            terms: TERMS,
            ..MailRelaySettings::default()
        },
    )
}

/// The `Message-ID` values that Mailpit holds, read from its HTTP API.
#[expect(
    clippy::disallowed_methods,
    reason = "the test reads the Mailpit API over a plain socket"
)]
async fn mailpit_message_ids() -> Vec<String> {
    fn env(name: &str) -> String {
        #[expect(
            clippy::disallowed_methods,
            reason = "the test stack is described by the environment"
        )]
        let value = std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
        value
    }
    let address = format!("{}:{}", env("SMTP_HOST"), env("MAILPIT_UI_PORT"));
    let mut stream = tokio::net::TcpStream::connect(&address).await.unwrap();
    let request = format!("GET /api/v1/messages?limit=500 HTTP/1.0\r\nHost: {address}\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    let text = String::from_utf8(response).unwrap();
    let body = text.split_once("\r\n\r\n").unwrap().1;
    let document: serde_json::Value = serde_json::from_str(body).unwrap();
    document["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|message| message["MessageID"].as_str().unwrap().to_owned())
        .collect()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_pending_row_whose_token_is_gone_ends_skipped_and_no_mail_is_sent(pool: PgPool) {
    let clock = clock();
    write(&pool, &clock, &[intent(41, "primary", true)]).await;
    let relay = relay(store(&pool, &clock), Ok(false), smtp());

    let outcome = relay.run_once().await;

    assert_eq!(outcome, Outcome::Skipped);
    assert_eq!(status_of(&pool, 41).await.0, "skipped");
    let wanted = format!("{}@example.com", sha_prefix(&pool, 41).await);
    assert!(!mailpit_message_ids().await.contains(&wanted));
}

/// The local part of the `Message-ID` of the delivery of event `number`.
async fn sha_prefix(pool: &PgPool, number: u128) -> String {
    let message_id: String =
        sqlx::query_scalar("SELECT message_id FROM mail_deliveries WHERE event_id = $1")
            .bind(uuid::Uuid::from_u128(number))
            .fetch_one(pool)
            .await
            .unwrap();
    message_id.split('@').next().unwrap().to_owned()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_worker_that_stalls_after_its_claim_is_replaced_and_exactly_one_mail_reaches_mailpit(
    pool: PgPool,
) {
    let clock = clock();
    write(&pool, &clock, &[intent(42, "primary", true)]).await;
    let wanted = format!("{}@example.com", sha_prefix(&pool, 42).await);
    // Mailpit keeps the mail of earlier runs: count what this run adds.
    let before = mailpit_message_ids()
        .await
        .iter()
        .filter(|id| **id == wanted)
        .count();
    let stalled = store(&pool, &clock).claim(TERMS).await.unwrap().unwrap();
    clock.advance(PAST_LEASE);

    let outcome = relay(store(&pool, &clock), Ok(true), smtp())
        .run_once()
        .await;
    let stale_renewal = store(&pool, &clock).renew(&stalled, LEASE).await.unwrap();
    let stale_write = store(&pool, &clock).mark_sent(&stalled).await.unwrap();

    assert_eq!(outcome, Outcome::Sent);
    assert!(!stale_renewal);
    assert!(!stale_write);
    let received = mailpit_message_ids().await;
    assert_eq!(
        received
            .iter()
            .filter(|id| **id == wanted)
            .count()
            .saturating_sub(before),
        1
    );
}
