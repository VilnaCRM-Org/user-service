//! Settings of the test stack (PostgreSQL), read from the environment the Make targets export.

use std::time::Duration;

use shared_domain::UuidGenerator as _;
use shared_infrastructure::id::UuidV7Generator;
use shared_infrastructure::kafka::{KafkaSecurity, KafkaSettings, SaslCredentials, SaslMechanism};
use shared_infrastructure::persistence::PostgresSettings;

/// URL that nothing listens on: the "unreachable database" case. No container is stopped.
pub(crate) const DEAD_DATABASE_URL: &str = "postgres://app:unused@127.0.0.1:1/app";

#[expect(
    clippy::disallowed_methods,
    reason = "the test stack is described by the environment"
)]
pub(crate) fn env(name: &str) -> String {
    std::env::var(name)
        .unwrap_or_else(|_| panic!("{name} is not set; run the tests through `make`"))
}

/// Settings of the test database `app_test`. The acquire timeout also covers opening the first
/// connection, so it is long: a test that must succeed does not depend on the speed of the machine.
pub(crate) fn postgres_settings() -> PostgresSettings {
    PostgresSettings {
        url: env("DATABASE_URL"),
        max_connections: 2,
        acquire_timeout: Duration::from_secs(30),
        statement_timeout: Duration::from_secs(5),
    }
}

/// Settings of the plaintext listener of the test broker.
pub(crate) fn kafka_settings() -> KafkaSettings {
    KafkaSettings {
        bootstrap_servers: env("KAFKA_BOOTSTRAP_SERVERS"),
        client_id: "integration".to_owned(),
        security: KafkaSecurity::Plaintext,
        request_timeout: Duration::from_secs(10),
        tls_ca_file: None,
    }
}

/// Settings of the `SASL_SSL` (SCRAM-SHA-512) listener, whose certificate a private CA signed.
pub(crate) fn kafka_tls_settings() -> KafkaSettings {
    KafkaSettings {
        bootstrap_servers: env("KAFKA_SASL_SSL_BOOTSTRAP_SERVERS"),
        security: KafkaSecurity::SaslSsl(SaslCredentials {
            mechanism: SaslMechanism::ScramSha512,
            username: env("KAFKA_SASL_USERNAME"),
            password: env("KAFKA_SASL_PASSWORD"),
        }),
        tls_ca_file: Some(env("KAFKA_TLS_CA_FILE")),
        ..kafka_settings()
    }
}

/// A topic or group name that no other test or earlier run used.
pub(crate) fn unique(name: &str) -> String {
    format!("{name}-{}", UuidV7Generator.generate().as_uuid().simple())
}

/// Creates a topic of three partitions; the service never creates topics itself.
pub(crate) async fn create_topic(name: &str) {
    let settings = kafka_settings();
    let client = krafka::Kafka::builder(settings.bootstrap_servers.as_str())
        .connect()
        .await
        .unwrap();
    let topic = krafka::admin::NewTopic::new(name, 3, 1).unwrap();
    let created = client
        .admin()
        .create_topics([topic], krafka::admin::CreateTopicsOptions::default())
        .await
        .unwrap();
    assert!(created.values().all(Result::is_ok), "{created:?}");
    drop(client);
}

/// A new topic of its own.
pub(crate) async fn new_topic(name: &str) -> String {
    let topic = unique(name);
    create_topic(&topic).await;
    topic
}
