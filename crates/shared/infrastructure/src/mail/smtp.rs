//! The SMTP transport: lettre over rustls (aws-lc-rs), never native-tls or openssl.
//!
//! A reply of the relay decides what a failure means to the relay loop: a refused recipient or a
//! refused message is final, and everything else (a 4xx, a timeout, a connection that broke or a
//! failed TLS handshake) is a temporary failure that the delivery survives.

use std::sync::Arc;
use std::time::Duration;

use lettre::address::Envelope;
use lettre::transport::smtp::AsyncSmtpTransportBuilder;
use lettre::transport::smtp::Error as SmtpError;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Address, AsyncSmtpTransport, AsyncTransport as _, Tokio1Executor};
use shared_domain::Clock;
use shared_domain::port::mail::{DeliveryFailure, MailTransport, RenderedMail};
use time::OffsetDateTime;

use super::mime::{Sender, compose};

/// How the connection to the relay is secured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpEncryption {
    /// A plain connection (Mailpit in development).
    None,
    /// A plain connection upgraded with `STARTTLS`; the upgrade is required.
    StartTls,
    /// TLS from the first byte.
    Tls,
}

/// How to reach the relay.
#[derive(Clone)]
pub struct SmtpSettings {
    /// Host of the relay.
    pub host: String,
    /// Port of the relay.
    pub port: u16,
    /// User name; no authentication when empty.
    pub username: String,
    /// Password.
    pub password: String,
    /// Transport security.
    pub encryption: SmtpEncryption,
    /// Timeout of one exchange.
    pub timeout: Duration,
    /// The address every mail is sent from.
    pub sender: String,
}

impl std::fmt::Debug for SmtpSettings {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SmtpSettings")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("encryption", &self.encryption)
            .finish_non_exhaustive()
    }
}

/// The transport could not be set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SmtpSetupError {
    /// The sender is not an address.
    #[error("the sender is not a valid address")]
    Sender,
    /// The host cannot be used for a secured connection.
    #[error("the SMTP host cannot be used for a secured connection")]
    Host,
}

/// The relay as a [`MailTransport`].
#[derive(Debug)]
pub struct SmtpTransport {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    sender: Sender,
    clock: Arc<dyn Clock>,
    timeout: Duration,
}

impl SmtpTransport {
    /// A transport for `settings` that dates its mails with `clock`; nothing is contacted before
    /// the first mail.
    ///
    /// # Errors
    ///
    /// [`SmtpSetupError`] for an invalid sender or a host that is no domain.
    pub fn new(settings: &SmtpSettings, clock: Arc<dyn Clock>) -> Result<Self, SmtpSetupError> {
        let sender = Sender::parse(&settings.sender).ok_or(SmtpSetupError::Sender)?;
        let mut builder = builder(settings)?
            .port(settings.port)
            .timeout(Some(settings.timeout));
        if !settings.username.is_empty() {
            builder = builder.credentials(Credentials::new(
                settings.username.clone(),
                settings.password.clone(),
            ));
        }
        Ok(Self {
            transport: builder.build(),
            sender,
            clock,
            timeout: settings.timeout,
        })
    }

    /// The envelope and the bytes of `mail`.
    fn message(&self, mail: &RenderedMail) -> Result<(Envelope, Vec<u8>), DeliveryFailure> {
        let to = mail
            .to
            .parse::<Address>()
            .map_err(|_error| DeliveryFailure::PermanentRejection)?;
        let bytes = compose(
            &self.sender,
            &to,
            mail,
            OffsetDateTime::from(self.clock.now()),
        )
        .or(Err(DeliveryFailure::MessageRejected))?;
        let envelope = Envelope::new(Some(self.sender.address().clone()), vec![to])
            .or(Err(DeliveryFailure::MessageRejected))?;
        Ok((envelope, bytes))
    }

    async fn deliver(&self, mail: &RenderedMail) -> Result<(), DeliveryFailure> {
        let (envelope, bytes) = self.message(mail)?;
        // The timeout of lettre bounds one read or write; a relay that accepts the connection and
        // then never speaks would hold the delivery for ever, so the whole attempt has a limit too.
        match tokio::time::timeout(self.timeout, self.transport.send_raw(&envelope, &bytes)).await {
            Ok(sent) => sent.map(|_response| ()).map_err(|error| refused(&error)),
            Err(_elapsed) => Err(timed_out()),
        }
    }
}

/// The failure of an attempt that the relay did not answer in time: a temporary one.
fn timed_out() -> DeliveryFailure {
    tracing::warn!("the SMTP relay did not answer within its timeout");
    classify(None, false)
}

fn refused(error: &SmtpError) -> DeliveryFailure {
    tracing::warn!(%error, "the SMTP relay did not take a mail");
    classify(error.status().map(u16::from), error.is_permanent())
}

fn builder(settings: &SmtpSettings) -> Result<AsyncSmtpTransportBuilder, SmtpSetupError> {
    // lettre names the host only when it connects; a host that is no domain is refused here.
    format!("postmaster@{}", settings.host)
        .parse::<Address>()
        .map_err(|_error| SmtpSetupError::Host)?;
    match settings.encryption {
        SmtpEncryption::None => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(
            settings.host.clone(),
        )),
        SmtpEncryption::StartTls => {
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&settings.host)
                .map_err(|_error| SmtpSetupError::Host)
        }
        SmtpEncryption::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(&settings.host)
            .map_err(|_error| SmtpSetupError::Host),
    }
}

/// What a failure of the relay means: `status` is the reply code when there was a reply.
///
/// Of the permanent refusals, 550, 551 and 553 name the mailbox and are a refused recipient; any
/// other 5xx refuses the message. A temporary 450 names the mailbox too (the recipient breaker
/// counts it); every other failure, replies and non-replies alike, is a temporary failure.
#[must_use]
pub const fn classify(status: Option<u16>, permanent: bool) -> DeliveryFailure {
    match (permanent, status) {
        (true, Some(550 | 551 | 553)) => DeliveryFailure::PermanentRejection,
        (true, _) => DeliveryFailure::MessageRejected,
        (false, Some(450)) => DeliveryFailure::Transient { rcpt_stage: true },
        (false, _) => DeliveryFailure::Transient { rcpt_stage: false },
    }
}

#[async_trait::async_trait]
impl MailTransport for SmtpTransport {
    async fn send(&self, mail: &RenderedMail) -> Result<(), DeliveryFailure> {
        self.deliver(mail).await
    }
}

#[cfg(test)]
mod tests;
