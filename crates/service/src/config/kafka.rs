//! Kafka and the delivery of events: brokers, topics, retries and the idempotence window.

use std::time::Duration;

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
        outbox_retention_days: u32 = "OUTBOX_PUBLISHED_RETENTION_DAYS" "outbox-published-retention-days", Fallback::Value("7"), read::int(1..=365),
            "Days a published outbox row is kept before `reap` removes it";
    }
}
