//! Kafka and the delivery of events: brokers, topics, retries and the idempotence window.

use std::time::Duration;

use shared_infrastructure::kafka::{
    KafkaSecurity, KafkaSettings as KafkaClientSettings, SaslCredentials, SaslMechanism,
};

use super::catalogue::{Fallback, group};
use super::read::{self, Secret};

group! {
    /// The arguments of the Kafka group.
    KafkaArgs, KafkaSettings, KAFKA {
        bootstrap_servers: String = "KAFKA_BOOTSTRAP_SERVERS" "kafka-bootstrap-servers", Fallback::Value("kafka:9092"), read::non_empty,
            "Comma-separated bootstrap servers of the Kafka cluster";
        client_id: String = "KAFKA_CLIENT_ID" "kafka-client-id", Fallback::Value("user-service"), read::non_empty,
            "Client id the service presents to Kafka";
        security_protocol: String = "KAFKA_SECURITY_PROTOCOL" "kafka-security-protocol", Fallback::Value("plaintext"),
            read::one_of(&["plaintext", "ssl", "sasl_plaintext", "sasl_ssl"]),
            "Security protocol: `plaintext`, `ssl`, `sasl_plaintext` or `sasl_ssl`";
        sasl_mechanism: String = "KAFKA_SASL_MECHANISM" "kafka-sasl-mechanism", Fallback::Value(""), read::text,
            "SASL mechanism when the protocol is a SASL one";
        sasl_username: String = "KAFKA_SASL_USERNAME" "kafka-sasl-username", Fallback::Value(""), read::text,
            "SASL user name";
        sasl_password: Secret = "KAFKA_SASL_PASSWORD" "kafka-sasl-password", Fallback::Value(""), read::secret,
            "SASL password";
        ssl_ca_file: String = "KAFKA_SSL_CA_FILE" "kafka-ssl-ca-file", Fallback::Value(""), read::text,
            "PEM file of the certificate authority of the brokers, trusted in place of the public ones; the public ones when empty";
        notification_topic: String = "KAFKA_NOTIFICATION_TOPIC" "kafka-notification-topic", Fallback::Value("notifications"), read::non_empty,
            "Topic of the account notifications";
        events_topic: String = "KAFKA_EVENTS_TOPIC" "kafka-events-topic", Fallback::Value("user.events.v1"), read::non_empty,
            "Topic of the domain events";
        consumer_group: String = "KAFKA_CONSUMER_GROUP" "kafka-consumer-group", Fallback::Value("user-service"), read::non_empty,
            "Consumer group of the consumers of this service";
        delivery_timeout: Duration = "KAFKA_DELIVERY_TIMEOUT_MS" "kafka-delivery-timeout-ms", Fallback::Value("5000"), read::millis(1..=300_000),
            "Milliseconds a produced message may take to be acknowledged";
        retry_delay: Duration = "KAFKA_RETRY_DELAY_MS" "kafka-retry-delay-ms", Fallback::Value("60000"), read::millis(1..=86_400_000),
            "Milliseconds before a failed message is retried (PHP `MESSENGER_RETRY_DELAY_MS`)";
        account_notifications_enabled: bool = "ACCOUNT_NOTIFICATIONS_ENABLED" "account-notifications-enabled", Fallback::Value("false"), read::flag,
            "Whether account notifications are published";
        processed_message_ttl: Duration = "PROCESSED_MESSAGE_TTL_SECONDS" "processed-message-ttl-seconds", Fallback::Value("604800"), read::seconds(1..=31_536_000),
            "Seconds a processed message is remembered for idempotence";
        processed_message_lease: Duration = "PROCESSED_MESSAGE_LEASE_SECONDS" "processed-message-lease-seconds", Fallback::Value("300"), read::seconds(1..=86_400),
            "Seconds a message being processed is leased to one worker";
        outbox_batch_size: u32 = "OUTBOX_BATCH_SIZE" "outbox-batch-size", Fallback::Value("100"), read::int(1..=1000),
            "Outbox rows the relay publishes per round";
        outbox_poll_interval: Duration = "OUTBOX_POLL_INTERVAL_MS" "outbox-poll-interval-ms", Fallback::Value("1000"), read::millis(10..=60_000),
            "Milliseconds the relay waits when a round found nothing to publish or the broker failed";
        outbox_lease: Duration = "OUTBOX_LEASE_MS" "outbox-lease-ms", Fallback::Value("30000"), read::millis(1..=3_600_000),
            "Milliseconds the relay holds the outbox rows it claimed; longer than `KAFKA_DELIVERY_TIMEOUT_MS`";
        worker_heartbeat_file: String = "WORKER_HEARTBEAT_FILE" "worker-heartbeat-file", Fallback::Value("/tmp/user-service-worker.heartbeat"), read::non_empty,
            "File that a worker loop touches once per round; `service healthcheck --worker` reads its age";
        worker_heartbeat_max_age: Duration = "WORKER_HEARTBEAT_MAX_AGE_SECONDS" "worker-heartbeat-max-age-seconds", Fallback::Value("60"), read::seconds(1..=3600),
            "Seconds after which the heartbeat file of a worker counts as stale";
        outbox_retention_days: u32 = "OUTBOX_PUBLISHED_RETENTION_DAYS" "outbox-published-retention-days", Fallback::Value("14"), read::int(1..=365),
            "Days a published outbox row is kept before `reap` removes it";
        unconfirmed_account_ttl: Duration = "UNCONFIRMED_ACCOUNT_TTL" "unconfirmed-account-ttl", Fallback::Value("2592000"), read::seconds(86_400..=31_536_000),
            "Seconds an account may stay unconfirmed before `reap` removes it with its sessions, passkeys, provider accounts and OAuth credentials (30 days)";
        consumer_max_attempts: u32 = "CONSUMER_MAX_ATTEMPTS" "consumer-max-attempts", Fallback::Value("3"), read::int(1..=20),
            "Handling attempts of one message, the first included, before it goes to the dead-letter topic";
        consumer_poll_wait: Duration = "CONSUMER_POLL_WAIT_MS" "consumer-poll-wait-ms", Fallback::Value("1000"), read::millis(10..=60_000),
            "Milliseconds one poll of the consumer waits for records, and its rest after a failed poll";
    }
}

impl KafkaSettings {
    /// The connection settings of the Kafka clients.
    ///
    /// # Errors
    ///
    /// The problem of `KAFKA_SASL_MECHANISM` or of `KAFKA_SASL_USERNAME` when the protocol is a SASL
    /// one and the mechanism is not one of `PLAIN`, `SCRAM-SHA-256` and `SCRAM-SHA-512` or the user
    /// name is empty, and of `KAFKA_SSL_CA_FILE` when the protocol is a TLS one and the file holds no
    /// certificate. The reason never holds a value.
    pub fn client(&self) -> Result<KafkaClientSettings, (&'static str, String)> {
        let security = match self.security_protocol.as_str() {
            "ssl" => KafkaSecurity::Ssl,
            "sasl_plaintext" => KafkaSecurity::SaslPlaintext(self.credentials()?),
            "sasl_ssl" => KafkaSecurity::SaslSsl(self.credentials()?),
            _ => KafkaSecurity::Plaintext,
        };
        Ok(KafkaClientSettings {
            bootstrap_servers: self.bootstrap_servers.clone(),
            client_id: self.client_id.clone(),
            security,
            ca_file: self.ca_file()?,
            request_timeout: self.delivery_timeout,
        })
    }

    /// The file of the certificate authority, checked here so that a missing mount stops the start
    /// and not the first event.
    fn ca_file(&self) -> Result<Option<String>, (&'static str, String)> {
        let tls = matches!(self.security_protocol.as_str(), "ssl" | "sasl_ssl");
        if !tls || self.ssl_ca_file.is_empty() {
            return Ok(None);
        }
        let readable = std::fs::read_to_string(&self.ssl_ca_file)
            .is_ok_and(|pem| pem.contains("-----BEGIN CERTIFICATE-----"));
        if readable {
            Ok(Some(self.ssl_ca_file.clone()))
        } else {
            Err((
                "KAFKA_SSL_CA_FILE",
                "must name a readable PEM file with a certificate".to_owned(),
            ))
        }
    }

    fn credentials(&self) -> Result<SaslCredentials, (&'static str, String)> {
        let mechanism = match self.sasl_mechanism.to_ascii_uppercase().as_str() {
            "PLAIN" => SaslMechanism::Plain,
            "SCRAM-SHA-256" => SaslMechanism::ScramSha256,
            "SCRAM-SHA-512" => SaslMechanism::ScramSha512,
            _ => {
                return Err((
                    "KAFKA_SASL_MECHANISM",
                    "must be PLAIN, SCRAM-SHA-256 or SCRAM-SHA-512 with a SASL protocol".to_owned(),
                ));
            }
        };
        if self.sasl_username.is_empty() {
            return Err((
                "KAFKA_SASL_USERNAME",
                "must be set with a SASL protocol".to_owned(),
            ));
        }
        Ok(SaslCredentials {
            mechanism,
            username: self.sasl_username.clone(),
            password: self.sasl_password.expose().to_owned(),
        })
    }
}

#[cfg(test)]
mod tests;
