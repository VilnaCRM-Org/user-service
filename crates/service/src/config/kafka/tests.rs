use rstest::rstest;

use test_support::keys::AUTHORITY_PEM;

use super::*;
use crate::config::catalogue::Raw as _;
use crate::config::read;

fn settings(arguments: &[(&'static str, &str)]) -> KafkaSettings {
    let mut args = KafkaArgs::default();
    for (name, value) in arguments {
        match *name {
            "KAFKA_SECURITY_PROTOCOL" => args.security_protocol = Some((*value).to_owned()),
            "KAFKA_SASL_MECHANISM" => args.sasl_mechanism = Some((*value).to_owned()),
            "KAFKA_SASL_USERNAME" => args.sasl_username = Some((*value).to_owned()),
            "KAFKA_SASL_PASSWORD" => args.sasl_password = Some((*value).to_owned()),
            "KAFKA_SSL_CA_FILE" => args.ssl_ca_file = Some((*value).to_owned()),
            other => panic!("unexpected {other}"),
        }
    }
    let mut collector = read::Collector::default();
    KafkaSettings::parse(&mut collector, &args).unwrap()
}

#[test]
fn the_defaults_give_a_plaintext_client_of_the_documented_values() {
    let client = settings(&[]).client().unwrap();

    assert_eq!(client.bootstrap_servers, "kafka:9092");
    assert_eq!(client.client_id, "user-service");
    assert_eq!(client.security, KafkaSecurity::Plaintext);
    assert_eq!(client.request_timeout, Duration::from_secs(5));
}

#[test]
fn the_outbox_variables_default_to_a_hundred_rows_and_a_second() {
    let parsed = settings(&[]);

    assert_eq!(parsed.outbox_batch_size, 100);
    assert_eq!(parsed.outbox_poll_interval, Duration::from_secs(1));
}

#[test]
fn the_outbox_lease_defaults_to_thirty_seconds_and_outlasts_the_delivery_timeout() {
    let parsed = settings(&[]);

    assert_eq!(parsed.outbox_lease, Duration::from_secs(30));
    assert!(parsed.outbox_lease > parsed.delivery_timeout);
}

#[test]
fn ssl_needs_no_credentials() {
    let client = settings(&[("KAFKA_SECURITY_PROTOCOL", "ssl")])
        .client()
        .unwrap();

    assert_eq!(client.security, KafkaSecurity::Ssl);
}

/// The path of a new file with `content`; `name` keeps the files of the tests apart.
fn file(name: &str, content: &str) -> String {
    let path =
        std::env::temp_dir().join(format!("kafka-authority-{}-{name}.crt", std::process::id()));
    std::fs::write(&path, content).unwrap();
    path.to_str().unwrap().to_owned()
}

#[test]
fn the_authority_of_the_brokers_reaches_a_tls_client() {
    let path = file("valid", AUTHORITY_PEM);
    let client = settings(&[
        ("KAFKA_SECURITY_PROTOCOL", "ssl"),
        ("KAFKA_SSL_CA_FILE", &path),
    ])
    .client()
    .unwrap();

    assert_eq!(client.ca_file, Some(path));
}

#[test]
fn a_tls_client_without_an_authority_keeps_the_public_ones() {
    let client = settings(&[("KAFKA_SECURITY_PROTOCOL", "ssl")])
        .client()
        .unwrap();

    assert_eq!(client.ca_file, None);
}

#[test]
fn an_authority_file_without_a_certificate_names_the_variable_and_not_the_path() {
    let empty = file("empty", "no certificate");
    for path in [empty.as_str(), "/nonexistent/ca.crt"] {
        let problem = settings(&[
            ("KAFKA_SECURITY_PROTOCOL", "ssl"),
            ("KAFKA_SSL_CA_FILE", path),
        ])
        .client()
        .unwrap_err();

        assert_eq!(problem.0, "KAFKA_SSL_CA_FILE");
        assert!(!problem.1.contains(path));
    }
}

#[test]
fn a_protocol_without_tls_does_not_read_the_authority() {
    let client = settings(&[("KAFKA_SSL_CA_FILE", "/nonexistent/ca.crt")])
        .client()
        .unwrap();

    assert_eq!(client.ca_file, None);
}

type Wrap = fn(SaslCredentials) -> KafkaSecurity;

#[rstest]
#[case("PLAIN", SaslMechanism::Plain)]
#[case("scram-sha-256", SaslMechanism::ScramSha256)]
#[case("SCRAM-SHA-512", SaslMechanism::ScramSha512)]
fn a_sasl_protocol_takes_the_mechanism_and_the_credentials(
    #[case] mechanism: &str,
    #[case] expected: SaslMechanism,
) {
    let wrappers: [(&str, Wrap); 2] = [
        ("sasl_plaintext", KafkaSecurity::SaslPlaintext),
        ("sasl_ssl", KafkaSecurity::SaslSsl),
    ];
    for (protocol, wrap) in wrappers {
        let client = settings(&[
            ("KAFKA_SECURITY_PROTOCOL", protocol),
            ("KAFKA_SASL_MECHANISM", mechanism),
            ("KAFKA_SASL_USERNAME", "writer"),
            ("KAFKA_SASL_PASSWORD", "pw"),
        ])
        .client()
        .unwrap();

        assert_eq!(
            client.security,
            wrap(SaslCredentials {
                mechanism: expected,
                username: "writer".to_owned(),
                password: "pw".to_owned(),
            })
        );
    }
}

#[test]
fn a_sasl_protocol_without_a_known_mechanism_names_the_variable() {
    let problem = settings(&[
        ("KAFKA_SECURITY_PROTOCOL", "sasl_ssl"),
        ("KAFKA_SASL_MECHANISM", "GSSAPI"),
    ])
    .client()
    .unwrap_err();

    assert_eq!(problem.0, "KAFKA_SASL_MECHANISM");
    assert!(!problem.1.contains("GSSAPI"));
}

#[test]
fn a_sasl_protocol_without_a_user_name_names_the_variable() {
    let problem = settings(&[
        ("KAFKA_SECURITY_PROTOCOL", "sasl_plaintext"),
        ("KAFKA_SASL_MECHANISM", "PLAIN"),
    ])
    .client()
    .unwrap_err();

    assert_eq!(problem.0, "KAFKA_SASL_USERNAME");
}

#[test]
fn the_outbox_variables_are_in_the_catalogue() {
    let args = KafkaArgs {
        outbox_batch_size: Some("7".to_owned()),
        ..KafkaArgs::default()
    };

    assert_eq!(args.raw("OUTBOX_BATCH_SIZE"), Some("7"));
    assert!(
        KAFKA
            .iter()
            .any(|variable| variable.name == "OUTBOX_POLL_INTERVAL_MS")
    );
}
