//! Tests of the connection settings, with the in-memory broker of the client.

use std::sync::Arc;
use std::time::Duration;

use krafka::KrafkaError;
use krafka::error::ErrorCode;
use krafka::testing::FakeBroker;
use rstest::rstest;
use shared_domain::port::consumption::{IncomingRecord, MessageSource as _};

use super::*;

/// Topic that the test broker holds with one partition.
pub(crate) const TOPIC: &str = "user.events.v1";

/// Time-out of every client call of these tests.
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);

/// The limit of every awaited call of a test.
const TEST_LIMIT: Duration = Duration::from_secs(60);

/// The settings of the adapters of these tests.
pub(crate) fn settings(security: KafkaSecurity) -> KafkaSettings {
    KafkaSettings {
        bootstrap_servers: "localhost:9092".to_owned(),
        client_id: "user-service".to_owned(),
        security,
        ca_file: None,
        request_timeout: REQUEST_TIMEOUT,
    }
}

/// Awaits `future` within [`TEST_LIMIT`].
pub(crate) async fn bounded_test<F: Future>(future: F) -> F::Output {
    tokio::time::timeout(TEST_LIMIT, future)
        .await
        .expect("the call must end on its own")
}

/// The most polls of [`read`]; an empty one waits a second of the paused clock.
const MOST_POLLS: usize = 20;

/// Polls `source` until `count` records arrived, at most [`MOST_POLLS`] times: a source that hands
/// out nothing ends the test and does not hang it.
pub(crate) async fn read(source: &KrafkaSource, count: usize) -> Vec<IncomingRecord> {
    let mut records = Vec::new();
    for _ in 0..MOST_POLLS {
        records.extend(
            bounded_test(source.poll(Duration::from_secs(1)))
                .await
                .unwrap(),
        );
        if records.len() >= count {
            break;
        }
    }
    records
}

/// An in-memory broker of one node that holds the topics of the tests with one partition each.
pub(crate) struct Broker {
    pub(crate) fake: Arc<FakeBroker>,
}

impl Broker {
    pub(crate) fn start(topics: &[&str]) -> Self {
        let fake = FakeBroker::start_in_memory(1);
        for topic in topics {
            assert!(fake.create_topic(topic, 1));
        }
        Self {
            fake: Arc::new(fake),
        }
    }

    /// The connector of the plaintext test settings on this broker.
    pub(crate) fn connector(&self) -> Connector {
        let fake = Arc::clone(&self.fake);
        Connector::with_builder(settings(KafkaSecurity::Plaintext), move || fake.kafka())
    }
}

fn credentials(mechanism: SaslMechanism) -> SaslCredentials {
    SaslCredentials {
        mechanism,
        username: "writer".to_owned(),
        password: "not-a-real-pass".to_owned(),
    }
}

#[test]
fn the_debug_output_of_credentials_hides_the_password() {
    let shown = format!("{:?}", credentials(SaslMechanism::Plain));

    assert!(shown.contains("writer"));
    assert!(shown.contains("<redacted>"));
    assert!(!shown.contains("not-a-real-pass"));
}

#[test]
fn a_connector_shows_no_secret_in_its_debug_output() {
    let connector = Connector::new(settings(KafkaSecurity::SaslSsl(credentials(
        SaslMechanism::ScramSha512,
    ))));

    let shown = format!("{connector:?}");

    assert!(shown.contains("user-service"));
    assert!(!shown.contains("not-a-real-pass"));
}

#[rstest]
#[case::plaintext(
    KafkaSecurity::Plaintext,
    "security_protocol: Plaintext, sasl_mechanism: None, plain_credentials: None, scram_credentials: None"
)]
#[case::ssl(
    KafkaSecurity::Ssl,
    "security_protocol: Ssl, sasl_mechanism: None, plain_credentials: None"
)]
#[case::plain(
    KafkaSecurity::SaslPlaintext(credentials(SaslMechanism::Plain)),
    "security_protocol: SaslPlaintext, sasl_mechanism: Some(Plain), plain_credentials: Some(PlainCredentials { username: \"writer\""
)]
#[case::scram_256(
    KafkaSecurity::SaslPlaintext(credentials(SaslMechanism::ScramSha256)),
    "security_protocol: SaslPlaintext, sasl_mechanism: Some(ScramSha256), plain_credentials: None, scram_credentials: Some(ScramCredentials { username: \"writer\""
)]
#[case::scram_512(
    KafkaSecurity::SaslSsl(credentials(SaslMechanism::ScramSha512)),
    "security_protocol: SaslSsl, sasl_mechanism: Some(ScramSha512), plain_credentials: None, scram_credentials: Some(ScramCredentials { username: \"writer\""
)]
fn every_security_protocol_has_the_client_configuration_of_its_mechanism(
    #[case] security: KafkaSecurity,
    #[case] expected: &str,
) {
    let shown = format!("{:?}", auth_config(&security, None));

    assert!(shown.contains(expected), "{shown}");
    assert_eq!(
        shown.contains("tls_config: Some"),
        matches!(security, KafkaSecurity::Ssl | KafkaSecurity::SaslSsl(_)),
        "{shown}"
    );
    assert!(!shown.contains("not-a-real-pass"));
}

#[test]
fn a_client_error_is_classified_by_what_failed() {
    let tls = KrafkaError::auth("TLS handshake failed: unknown issuer");
    let credentials = KrafkaError::auth("SASL authentication failed");
    let timeout = KrafkaError::Timeout {
        operation: "metadata".to_owned(),
    };
    let other = KrafkaError::config("bad");

    assert_eq!(Failure::of(&tls), Failure::Tls);
    assert_eq!(Failure::of(&credentials), Failure::Credentials);
    assert_eq!(Failure::of(&timeout), Failure::Timeout);
    assert_eq!(Failure::of(&other), Failure::Broker);
    assert_eq!(Failure::from(other), Failure::Broker);
}

#[rstest]
#[case(Failure::Tls, "tls")]
#[case(Failure::Credentials, "credentials")]
#[case(Failure::Timeout, "timeout")]
#[case(Failure::Broker, "broker")]
fn a_failure_is_logged_as_a_fixed_word_and_is_unavailable(
    #[case] failure: Failure,
    #[case] word: &str,
) {
    assert_eq!(failure.word(), word);
    assert_eq!(failure.log("publish"), MessagingError::Unavailable);
}

#[rstest]
#[case(ErrorCode::MessageTooLarge)]
#[case(ErrorCode::RecordListTooLarge)]
#[case(ErrorCode::InvalidRecord)]
fn a_refused_record_is_rejected_and_not_unavailable(#[case] code: ErrorCode) {
    let refused = Failure::of(&KrafkaError::broker(code, "refused"));

    assert_eq!(refused, Failure::Rejected);
    assert_eq!(refused.word(), "record");
    assert_eq!(refused.log("publish"), MessagingError::Rejected);
}

#[test]
fn another_broker_error_stays_unavailable() {
    let other = KrafkaError::broker(ErrorCode::NotEnoughReplicas, "wait");

    assert_eq!(Failure::of(&other), Failure::Broker);
}

#[tokio::test]
async fn a_connection_to_the_test_broker_is_made_with_the_settings() {
    let broker = Broker::start(&[TOPIC]);

    let connected = bounded_test(broker.connector().connect()).await;

    assert!(connected.is_ok());
    drop(connected);
}

#[rstest]
#[case::ssl(KafkaSecurity::Ssl)]
#[case::sasl_ssl(KafkaSecurity::SaslSsl(credentials(SaslMechanism::ScramSha512)))]
fn tls_verifies_the_brokers_against_the_configured_authority(#[case] security: KafkaSecurity) {
    let own = auth_config(&security, Some("/run/config/kafka/ca.crt"));
    let public = auth_config(&security, None);

    let trusted = own.tls_config().unwrap();
    assert_eq!(trusted.ca_cert_path(), Some("/run/config/kafka/ca.crt"));
    assert!(trusted.verify_server_cert());
    assert!(!trusted.use_native_roots());
    let default = public.tls_config().unwrap();
    assert_eq!(default.ca_cert_path(), None);
    assert!(default.verify_server_cert());
}

#[test]
fn a_protocol_without_tls_ignores_the_authority() {
    let config = auth_config(&KafkaSecurity::Plaintext, Some("/run/config/kafka/ca.crt"));

    assert!(config.tls_config().is_none());
}

#[tokio::test(start_paused = true)]
#[expect(
    clippy::disallowed_methods,
    reason = "the test needs an address that accepts and never answers"
)]
async fn a_connection_to_a_silent_address_ends_within_the_request_timeout() {
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = silent.local_addr().unwrap();
    let connector = Connector::new(KafkaSettings {
        bootstrap_servers: address.to_string(),
        ..settings(KafkaSecurity::Plaintext)
    });

    let failure = bounded_test(connector.connect()).await.unwrap_err();

    assert!(matches!(failure, Failure::Timeout | Failure::Broker));
    drop(silent);
}
