//! Every external dependency has a timeout, and a request that needs a dependency slower than its
//! timeout ends within the budget; the defaults of the timeouts are asserted here too.
//!
//! The slow dependency is a listener that accepts connections and never answers; no compose
//! container is slowed or stopped.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use shared_domain::port::flags::FlagEvaluator as _;
use shared_domain::port::kv::KeyValueStore as _;
use shared_domain::port::mail::{MailTransport as _, RenderedMail};
use shared_domain::port::messaging::{MessagePublisher as _, OutgoingRecord};
use shared_domain::port::storage::ObjectStore as _;
use shared_infrastructure::flags::{FlagsSettings, OfrepFlags};
use shared_infrastructure::kafka::{KafkaSecurity, KafkaSettings, KrafkaPublisher};
use shared_infrastructure::mail::{SmtpEncryption, SmtpSettings, SmtpTransport};
use shared_infrastructure::persistence::{PostgresSettings, connect_lazy};
use shared_infrastructure::storage::{ObjectStorage, S3Settings, StorageSettings};
use shared_infrastructure::valkey::{ValkeySettings, ValkeyStore};
use test_support::clock::FakeClock;
use tokio::time::Instant;
use user_infrastructure::social::{HttpBudget, ProviderHttp};

use crate::in_process::Stack;
use crate::support::silent_listener;

/// What a call may take beyond its timeout: scheduling, the retry bookkeeping and a loaded machine.
const SLACK: Duration = Duration::from_millis(1500);

const TIMEOUT: Duration = Duration::from_millis(300);

fn address() -> (std::net::TcpListener, String) {
    let listener = silent_listener();
    let address = listener.local_addr().unwrap().to_string();
    (listener, address)
}

/// Asserts that `elapsed` is within `budget` plus the slack.
fn within(elapsed: Duration, budget: Duration, what: &str) {
    assert!(
        elapsed <= budget.saturating_add(SLACK),
        "{what} took {elapsed:?} for a budget of {budget:?}"
    );
}

#[tokio::test]
async fn valkey_that_does_not_answer_is_unavailable_within_its_timeouts() {
    let (_listener, address) = address();
    let store = ValkeyStore::new(ValkeySettings {
        url: format!("redis://{address}/0"),
        connect_timeout: TIMEOUT,
        command_timeout: TIMEOUT,
        retry_after: Duration::from_secs(1),
        ca_pem: None,
    })
    .unwrap();

    let started = Instant::now();
    let answer = store.get("timeouts").await;

    assert!(answer.is_err());
    within(started.elapsed(), TIMEOUT.saturating_mul(2), "Valkey");
}

#[tokio::test]
async fn a_broker_that_does_not_answer_refuses_the_record_within_its_timeout() {
    let (_listener, address) = address();
    let publisher = KrafkaPublisher::new(KafkaSettings {
        bootstrap_servers: address,
        client_id: "timeouts".to_owned(),
        security: KafkaSecurity::Plaintext,
        ca_file: None,
        request_timeout: TIMEOUT,
    });

    let started = Instant::now();
    let answer = publisher
        .publish(OutgoingRecord {
            topic: "user.events.v1".to_owned(),
            key: Some("k".to_owned()),
            payload: b"{}".to_vec(),
            headers: Vec::new(),
        })
        .await;
    drop(publisher);

    assert!(answer.is_err());
    within(started.elapsed(), TIMEOUT.saturating_mul(3), "Kafka");
}

#[tokio::test]
async fn an_smtp_relay_that_does_not_answer_fails_the_mail_within_its_timeout() {
    let (listener, _address) = address();
    let port = listener.local_addr().unwrap().port();
    let transport = SmtpTransport::new(
        &SmtpSettings {
            host: "127.0.0.1".to_owned(),
            port,
            username: String::new(),
            password: String::new(),
            encryption: SmtpEncryption::None,
            timeout: TIMEOUT,
            sender: "noreply@example.test".to_owned(),
        },
        Arc::new(FakeClock::at(std::time::SystemTime::UNIX_EPOCH)),
    )
    .unwrap();

    let started = Instant::now();
    let answer = transport
        .send(&RenderedMail {
            message_id: "timeouts@example.test".to_owned(),
            to: "someone@example.test".to_owned(),
            subject: "subject".to_owned(),
            html: "<p>text</p>".to_owned(),
            text: "text".to_owned(),
        })
        .await;

    assert!(answer.is_err());
    within(started.elapsed(), TIMEOUT.saturating_mul(2), "SMTP");
}

#[tokio::test]
async fn an_object_store_that_does_not_answer_fails_the_request_within_its_timeout() {
    let (_listener, address) = address();
    let storage = ObjectStorage::new(&StorageSettings::S3(S3Settings {
        endpoint: Some(format!("http://{address}")),
        region: "us-east-1".to_owned(),
        bucket: "avatars".to_owned(),
        access_key_id: "key".to_owned(),
        secret_access_key: "secret".to_owned(),
        path_style: true,
        prefix: String::new(),
        timeout: TIMEOUT,
    }))
    .unwrap();

    let started = Instant::now();
    let answer = storage.get("avatar").await;

    assert!(answer.is_err());
    // The client repeats a failed call twice inside the retry budget of one timeout.
    within(started.elapsed(), TIMEOUT.saturating_mul(4), "object store");
}

#[tokio::test]
async fn a_provider_that_does_not_answer_fails_the_call_within_its_timeout() {
    let (_listener, address) = address();
    let http = ProviderHttp::new(HttpBudget {
        connect_timeout: TIMEOUT,
        timeout: TIMEOUT,
        max_retries: 0,
        retry_base_delay: Duration::from_millis(10),
    })
    .unwrap();

    let started = Instant::now();
    let answer = http
        .get_json(&format!("http://{address}/profile"), None)
        .await;

    assert!(answer.is_err());
    within(started.elapsed(), TIMEOUT, "the provider");
}

#[tokio::test]
async fn a_flag_relay_that_does_not_answer_gives_the_default_within_its_timeout() {
    let (_listener, address) = address();
    let started = Instant::now();
    let flags = OfrepFlags::new(&FlagsSettings {
        ofrep_url: Some(format!("http://{address}")),
        timeout: TIMEOUT,
    })
    .await;
    let value = flags.evaluate("feature", true).await;

    assert!(value, "the default is the answer");
    within(
        started.elapsed(),
        TIMEOUT.saturating_mul(2),
        "the flag relay",
    );
}

#[tokio::test]
async fn a_database_that_does_not_answer_fails_the_acquisition_within_its_timeout() {
    let (_listener, address) = address();
    let pool = connect_lazy(&PostgresSettings {
        url: format!("postgres://app:unused@{address}/app"),
        max_connections: 1,
        min_connections: 0,
        test_before_acquire: true,
        statement_cache_capacity: 100,
        idle_timeout: Duration::from_mins(5),
        max_lifetime: Duration::from_mins(30),
        lock_timeout: Duration::from_secs(5),
        idle_in_transaction_timeout: Duration::from_secs(30),
        acquire_timeout: TIMEOUT,
        statement_timeout: Duration::from_secs(5),
    })
    .unwrap();

    let started = Instant::now();
    let answer = pool.acquire().await;

    assert!(answer.is_err());
    within(started.elapsed(), TIMEOUT, "the database");
}

#[tokio::test]
async fn a_request_that_needs_a_database_that_does_not_answer_ends_within_the_request_timeout() {
    let (_listener, address) = address();
    let mut stack = Stack::new(&format!("postgres://app:unused@{address}/app"));
    stack.config.database.acquire_timeout = Duration::from_secs(60);
    stack.config.request_timeout = TIMEOUT;

    let started = Instant::now();
    let reply = stack
        .post(
            "/api/signin",
            json!({"email": "slow@timeouts.example", "password": "Granite-Lantern-3318"}),
        )
        .await;

    assert_eq!(reply.status, 503, "{}", reply.body);
    within(started.elapsed(), TIMEOUT, "the request");
}

/// The defaults of the timeouts; `docs/operations.md` lists the same values.
#[test]
fn every_timeout_has_its_documented_default() {
    use service::cli::ServeArgs;
    use service::config::Config;

    let mut args = ServeArgs {
        app_env: Some("test".to_owned()),
        ..ServeArgs::default()
    };
    args.database.url = Some("postgres://app:unused@127.0.0.1:1/app".to_owned());
    let config = Config::from_args(args).unwrap();

    let seconds = Duration::from_secs;
    let millis = Duration::from_millis;
    assert_eq!(config.request_timeout, seconds(10), "HTTP_REQUEST_TIMEOUT");
    assert_eq!(
        config.health_probe_timeout,
        seconds(3),
        "HEALTH_PROBE_TIMEOUT"
    );
    assert_eq!(
        config.shutdown_grace_period,
        seconds(10),
        "SHUTDOWN_GRACE_PERIOD"
    );
    assert_eq!(
        config.database.acquire_timeout,
        seconds(2),
        "DATABASE_ACQUIRE_TIMEOUT"
    );
    assert_eq!(
        config.database.statement_timeout,
        seconds(5),
        "DATABASE_STATEMENT_TIMEOUT"
    );
    assert_eq!(
        config.valkey.connect_timeout,
        millis(500),
        "VALKEY_CONNECT_TIMEOUT"
    );
    assert_eq!(
        config.valkey.command_timeout,
        millis(250),
        "VALKEY_COMMAND_TIMEOUT"
    );
    assert_eq!(
        config.kafka.delivery_timeout,
        seconds(5),
        "KAFKA_DELIVERY_TIMEOUT_MS"
    );
    assert_eq!(config.mail.smtp_timeout, seconds(5), "SMTP_TIMEOUT");
    assert_eq!(config.flags.timeout, millis(200), "FEATURE_FLAGS_TIMEOUT");
    assert_eq!(config.social.provider_connect_timeout, millis(1500));
    assert_eq!(config.social.provider_timeout, seconds(5));
}
