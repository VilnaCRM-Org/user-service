//! The Kafka adapters: the connection settings, how a client is built from them and the producer.
//!
//! A failed call is logged as a fixed reason (`tls`, `credentials`, `timeout`, `record` or
//! `broker`), never as the message of the client, which can name a host or a user. The port's error
//! is [`MessagingError::Rejected`] for a record the broker refuses and
//! [`MessagingError::Unavailable`] for everything else.

pub mod backlog;
pub mod consumer;
pub mod metadata;
pub mod producer;
pub mod redrive;

#[cfg(test)]
pub(crate) mod tests;

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use krafka::auth::{AuthConfig, TlsConfig};
use krafka::error::ErrorCode;
use krafka::{Kafka, KafkaBuilder, KrafkaError};
use shared_domain::port::messaging::MessagingError;
use tokio::time::error::Elapsed;

pub use backlog::{BacklogTarget, KrafkaBacklog};
pub use consumer::{KrafkaSource, SourceConfig};
pub use metadata::KrafkaMetadata;
pub use producer::KrafkaPublisher;
pub use redrive::dead_letter_source;

/// How long a handle may answer a metadata request from its cache.
const METADATA_MAX_AGE: Duration = Duration::from_secs(5);

/// The SASL mechanism of `KAFKA_SASL_MECHANISM`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaslMechanism {
    /// `PLAIN`.
    Plain,
    /// `SCRAM-SHA-256`.
    ScramSha256,
    /// `SCRAM-SHA-512`.
    ScramSha512,
}

/// The SASL credentials of a connection. `Debug` prints the password as `<redacted>`.
#[derive(Clone, PartialEq, Eq)]
pub struct SaslCredentials {
    /// The mechanism.
    pub mechanism: SaslMechanism,
    /// The user name.
    pub username: String,
    /// The password; never logged.
    pub password: String,
}

impl fmt::Debug for SaslCredentials {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SaslCredentials")
            .field("mechanism", &self.mechanism)
            .field("username", &self.username)
            .field("password", &format_args!("<redacted>"))
            .finish()
    }
}

/// The security protocol of `KAFKA_SECURITY_PROTOCOL`, with the credentials of the SASL ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KafkaSecurity {
    /// `plaintext`.
    Plaintext,
    /// `ssl`.
    Ssl,
    /// `sasl_plaintext`.
    SaslPlaintext(SaslCredentials),
    /// `sasl_ssl`.
    SaslSsl(SaslCredentials),
}

/// The connection settings of every Kafka client of the service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KafkaSettings {
    /// `host:port` entries joined with `,`.
    pub bootstrap_servers: String,
    /// The client id of every connection.
    pub client_id: String,
    /// The security protocol and its credentials.
    pub security: KafkaSecurity,
    /// The PEM file of the certificate authority of the brokers. Only it is trusted, in place of the
    /// public authorities; `None` keeps those. Unused by a protocol without TLS.
    pub ca_file: Option<String>,
    /// How long a produced message may take to be acknowledged, and how long a request may take.
    pub request_timeout: Duration,
}

/// Why a client call failed, as a fixed word for the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Failure {
    /// The TLS handshake failed.
    Tls,
    /// The broker refused the credentials.
    Credentials,
    /// The call did not end within its limit.
    Timeout,
    /// The broker refused the record itself.
    Rejected,
    /// Any other failure of the broker or the connection.
    Broker,
}

/// The start of the message of a failed TLS handshake (`KrafkaError::Auth`, whose other messages
/// are failed SASL exchanges).
const TLS_HANDSHAKE_FAILED: &str = "TLS handshake failed";

impl Failure {
    /// The value of the field `reason` of the log entry.
    #[must_use]
    pub(crate) const fn word(self) -> &'static str {
        match self {
            Self::Tls => "tls",
            Self::Credentials => "credentials",
            Self::Timeout => "timeout",
            Self::Rejected => "record",
            Self::Broker => "broker",
        }
    }

    /// The failure that a client error means.
    pub(crate) fn of(error: &KrafkaError) -> Self {
        if let KrafkaError::Auth { message, .. } = error {
            return if message.contains(TLS_HANDSHAKE_FAILED) {
                Self::Tls
            } else {
                Self::Credentials
            };
        }
        if matches!(error, KrafkaError::Timeout { .. }) {
            return Self::Timeout;
        }
        if matches!(error, KrafkaError::Broker { code, .. } if refuses_the_record(*code)) {
            Self::Rejected
        } else {
            Self::Broker
        }
    }

    /// Logs the failure of `operation` and answers the port's error.
    pub(crate) fn log(self, operation: &'static str) -> MessagingError {
        tracing::warn!(operation, reason = self.word(), "kafka call failed");
        self.answer()
    }

    /// The port's error for the failure.
    const fn answer(self) -> MessagingError {
        match self {
            Self::Rejected => MessagingError::Rejected,
            Self::Tls | Self::Credentials | Self::Timeout | Self::Broker => {
                MessagingError::Unavailable
            }
        }
    }
}

/// Whether the broker's code says that this record can never be written.
const fn refuses_the_record(code: ErrorCode) -> bool {
    matches!(
        code,
        ErrorCode::CorruptMessage
            | ErrorCode::MessageTooLarge
            | ErrorCode::RecordListTooLarge
            | ErrorCode::InvalidRecord
    )
}

impl From<KrafkaError> for Failure {
    fn from(error: KrafkaError) -> Self {
        Self::of(&error)
    }
}

/// The failure of a call whose limit elapsed.
pub(crate) const fn timed_out(_elapsed: Elapsed) -> Failure {
    Failure::Timeout
}

/// Makes the builder of every new handle: its bootstrap servers and its transport.
type Handles = Arc<dyn Fn() -> KafkaBuilder + Send + Sync>;

/// What the adapters share: the settings and how to start a handle.
#[derive(Clone)]
pub(crate) struct Connector {
    pub(crate) settings: Arc<KafkaSettings>,
    handles: Handles,
}

impl fmt::Debug for Connector {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Connector")
            .field("client_id", &self.settings.client_id)
            .finish_non_exhaustive()
    }
}

impl Connector {
    /// The connector of the brokers of the bootstrap servers.
    pub(crate) fn new(settings: KafkaSettings) -> Self {
        let bootstrap_servers = settings.bootstrap_servers.clone();
        Self::with_builder(settings, move || Kafka::builder(bootstrap_servers.as_str()))
    }

    /// The connector of the handles that `builder` starts: an in-process test broker hands out
    /// builders of its own transport. Every other setting of a handle comes from `settings`.
    pub(crate) fn with_builder<B>(settings: KafkaSettings, builder: B) -> Self
    where
        B: Fn() -> KafkaBuilder + Send + Sync + 'static,
    {
        Self {
            settings: Arc::new(settings),
            handles: Arc::new(builder),
        }
    }

    /// A new handle with the client id, the security and the time-outs of the settings.
    pub(crate) async fn connect(&self) -> Result<Kafka, Failure> {
        let settings = &self.settings;
        let connect = (self.handles)()
            .client_id(settings.client_id.as_str())
            .metadata_max_age(METADATA_MAX_AGE)
            .security(auth_config(&settings.security, settings.ca_file.as_deref()))
            .request_timeout(settings.request_timeout)
            .connect_timeout(settings.request_timeout)
            .connect();
        tokio::time::timeout(settings.request_timeout, connect)
            .await
            .map_err(timed_out)?
            .map_err(Failure::from)
    }
}

/// The security configuration of the client for `security`; TLS trusts `ca_file` when it is given.
fn auth_config(security: &KafkaSecurity, ca_file: Option<&str>) -> AuthConfig {
    match security {
        KafkaSecurity::Plaintext => AuthConfig::plaintext(),
        KafkaSecurity::Ssl => AuthConfig::ssl(tls(ca_file)),
        KafkaSecurity::SaslPlaintext(credentials) => sasl(credentials),
        KafkaSecurity::SaslSsl(credentials) => sasl(credentials).with_tls(tls(ca_file)),
    }
}

/// TLS that verifies the brokers against `ca_file`, or against the public authorities.
fn tls(ca_file: Option<&str>) -> TlsConfig {
    let config = TlsConfig::new();
    match ca_file {
        Some(path) => config.with_ca_cert(path),
        None => config,
    }
}

/// The SASL configuration over cleartext for `credentials`.
fn sasl(credentials: &SaslCredentials) -> AuthConfig {
    let (username, password) = (credentials.username.as_str(), credentials.password.as_str());
    match credentials.mechanism {
        SaslMechanism::Plain => AuthConfig::sasl_plain(username, password),
        SaslMechanism::ScramSha256 => AuthConfig::sasl_scram_sha256(username, password),
        SaslMechanism::ScramSha512 => AuthConfig::sasl_scram_sha512(username, password),
    }
}
