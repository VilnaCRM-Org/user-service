//! Mail ports: the durable intent of a mail, the store that delivers intents under a lease, the
//! currency check of the token a mail carries, the renderer and the SMTP transport.
//!
//! An intent is written in the transaction of the change that created its token; `mail-relay`
//! claims it, checks that the token is still the current one, renders the mail and sends it. A
//! claim carries a fencing token, so a worker that stalled after its lease ran out cannot record
//! the outcome of a delivery that another worker took over.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::i18n::Locale;
use crate::value_object::uuid::Uuid;

/// The three templates of the service: the PHP `email/*.html.twig` files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MailTemplate {
    /// `email/email_confirmation.html.twig`: the link that confirms an address.
    EmailConfirmation,
    /// `email/password_reset.html.twig`: the link and the token of a password reset.
    PasswordReset,
    /// `email/confirm.html.twig`: a heading with the subject and one paragraph of text; every
    /// notice and every e-mail-change mail uses it.
    Notice,
}

impl MailTemplate {
    /// Every template.
    pub const ALL: [Self; 3] = [Self::EmailConfirmation, Self::PasswordReset, Self::Notice];

    /// The name that is stored with an intent.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::EmailConfirmation => "email_confirmation",
            Self::PasswordReset => "password_reset",
            Self::Notice => "confirm",
        }
    }

    /// The template of a stored name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|template| template.name() == name)
    }
}

/// The kind of token a mail carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TokenKind {
    /// The token that confirms an account.
    Confirmation,
    /// The token of a password reset.
    PasswordReset,
    /// The token that confirms an e-mail change (sent to the new address).
    EmailChangeConfirm,
    /// The token that cancels an e-mail change (sent to the old address).
    EmailChangeCancel,
}

impl TokenKind {
    /// Every kind.
    pub const ALL: [Self; 4] = [
        Self::Confirmation,
        Self::PasswordReset,
        Self::EmailChangeConfirm,
        Self::EmailChangeCancel,
    ];

    /// The name that is stored with an intent.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Confirmation => "confirmation",
            Self::PasswordReset => "password_reset",
            Self::EmailChangeConfirm => "email_change_confirm",
            Self::EmailChangeCancel => "email_change_cancel",
        }
    }

    /// The kind of a stored name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// The token a mail carries, by the SHA-256 hash that the token tables store: the raw token only
/// exists in the encrypted payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenReference {
    /// What the token does.
    pub kind: TokenKind,
    /// The lower-case hex SHA-256 of the raw token.
    pub hash: String,
}

/// The identity of an intent: a delivery is written once per `(event, type, subscriber, role)`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DeliveryKey {
    /// The id of the event that caused the mail.
    pub event_id: Uuid,
    /// The wire name of the event type.
    pub event_type: String,
    /// The subscriber that wrote the intent.
    pub subscriber: String,
    /// Which of the mails of the subscriber this is (`confirmation`, `notice`, `old-address`, ...).
    pub role: String,
}

/// What a mail says, before it is rendered: the keys of its subject and text in the `messages`
/// catalogue and the values both are filled with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailIntent {
    /// The identity of the delivery.
    pub key: DeliveryKey,
    /// The address the mail goes to.
    pub recipient: String,
    /// The language of the mail.
    pub locale: Locale,
    /// The template of the body.
    pub template: MailTemplate,
    /// Key of the subject in the `messages` catalogue.
    pub subject_key: String,
    /// Key of the text in the `messages` catalogue.
    pub text_key: String,
    /// The values of the placeholders of the texts and of the template (`confirmationUrl`,
    /// `token`, `resetUrl`, ...).
    pub variables: BTreeMap<String, String>,
    /// The token that must still be current when the mail is sent; none for a notice.
    pub token: Option<TokenReference>,
}

/// A mail ready to hand to the SMTP relay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedMail {
    /// The deterministic `Message-ID` header, without angle brackets.
    pub message_id: String,
    /// The recipient.
    pub to: String,
    /// The subject.
    pub subject: String,
    /// The HTML body.
    pub html: String,
    /// The text alternative of the body.
    pub text: String,
}

/// An intent that a worker holds under a lease.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claim {
    /// The row of the delivery.
    pub id: Uuid,
    /// The fencing token: it grows with every claim of the row, and only the holder of the latest
    /// one may record an outcome.
    pub fence: i64,
    /// How many times the row has been claimed, this claim included.
    pub attempts: u32,
    /// How many recipient-level temporary refusals the row has had.
    pub rcpt_failures: u32,
    /// The deterministic `Message-ID` of every attempt of this delivery.
    pub message_id: String,
    /// The decrypted intent.
    pub intent: MailIntent,
}

/// Why a delivery ended `failed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureReason {
    /// The relay refused the recipient for good (a 5xx on `RCPT TO`).
    PermanentRejection,
    /// The relay refused the message for good (any other 5xx).
    MessageRejected,
    /// Temporary failures used up every attempt.
    MaxAttempts,
    /// Workers kept claiming the row and dying: the last attempt's lease ran out unanswered.
    LeaseExpired,
    /// The recipient was refused temporarily too many times.
    RcptBreakerExhausted,
}

impl FailureReason {
    /// The value stored in the `failure_reason` column.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::PermanentRejection => "permanent_rejection",
            Self::MessageRejected => "message_rejected",
            Self::MaxAttempts => "max_attempts",
            Self::LeaseExpired => "lease_expired",
            Self::RcptBreakerExhausted => "rcpt_breaker_exhausted",
        }
    }
}

/// The mail store could not be read or written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the mail delivery store failed")]
pub struct MailStoreError;

/// How the relay paces the claims of a worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeaseTerms {
    /// How long a claim is the worker's.
    pub lease: Duration,
    /// How many claims a delivery may use before it is failed.
    pub max_attempts: u32,
}

/// The `mail_deliveries` rows, as the relay uses them.
///
/// Every outcome is recorded against the fencing token of the claim and answers whether it was
/// recorded: `false` means another worker took the row over, and the caller leaves it alone.
#[async_trait::async_trait]
pub trait MailDeliveryStore: std::fmt::Debug + Send + Sync {
    /// Takes the oldest due pending delivery under a new lease. Rows whose last attempt's lease
    /// ran out are failed `lease_expired` first.
    async fn claim(&self, terms: LeaseTerms) -> Result<Option<Claim>, MailStoreError>;

    /// Extends the lease of `claim`; `false` when it is no longer the holder.
    async fn renew(&self, claim: &Claim, lease: Duration) -> Result<bool, MailStoreError>;

    /// Records that the mail was sent.
    async fn mark_sent(&self, claim: &Claim) -> Result<bool, MailStoreError>;

    /// Records that the mail is not sent because its token is no longer current.
    async fn mark_skipped(&self, claim: &Claim) -> Result<bool, MailStoreError>;

    /// Records that the delivery failed for good.
    async fn mark_failed(
        &self,
        claim: &Claim,
        reason: FailureReason,
    ) -> Result<bool, MailStoreError>;

    /// Puts the delivery back to pending, due after `delay`; `rcpt_stage` counts the failure
    /// against the recipient breaker.
    async fn release(
        &self,
        claim: &Claim,
        delay: Duration,
        rcpt_stage: bool,
    ) -> Result<bool, MailStoreError>;
}

/// The currency of a token could not be decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CurrencyError {
    /// Nothing is registered that can check this kind of token.
    #[error("no currency check is registered for this kind of token")]
    Unregistered,
    /// The token store failed.
    #[error("the token store failed")]
    Store,
}

/// Decides whether a token is still the one that a mail may carry: it exists, is not used, was not
/// replaced and has not expired.
#[async_trait::async_trait]
pub trait CurrencyCheck: std::fmt::Debug + Send + Sync {
    /// Whether `token` is current.
    async fn is_current(&self, token: &TokenReference) -> Result<bool, CurrencyError>;
}

/// An intent could not be rendered.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the mail could not be rendered: {reason}")]
pub struct RenderError {
    /// What went wrong; never contains a token.
    pub reason: String,
}

/// Turns an intent into a mail: translates the subject and the text, fills the template.
pub trait MailRenderer: std::fmt::Debug + Send + Sync {
    /// The mail of `intent` with the `Message-ID` `message_id`.
    ///
    /// # Errors
    ///
    /// [`RenderError`] when the template cannot be filled.
    fn render(&self, intent: &MailIntent, message_id: &str) -> Result<RenderedMail, RenderError>;
}

/// Why the SMTP relay did not take a mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DeliveryFailure {
    /// The relay refused the recipient for good.
    #[error("the SMTP relay refused the recipient")]
    PermanentRejection,
    /// The relay refused the message for good.
    #[error("the SMTP relay refused the message")]
    MessageRejected,
    /// The relay could not take the mail now; try again later.
    #[error("the SMTP relay could not take the mail now")]
    Transient {
        /// The refusal concerned the recipient (a 450 on `RCPT TO`).
        rcpt_stage: bool,
    },
}

/// The SMTP relay.
#[async_trait::async_trait]
pub trait MailTransport: std::fmt::Debug + Send + Sync {
    /// Hands `mail` to the relay.
    async fn send(&self, mail: &RenderedMail) -> Result<(), DeliveryFailure>;
}

#[cfg(test)]
mod tests;
