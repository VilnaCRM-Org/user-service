//! Mail with durable delivery intent: a mail is first a row (written in the transaction of the token
//! it carries) and is then delivered by `mail-relay`, once, under a lease.
//!
//! The ports live in `shared_domain::port::mail`; this module re-exports them and adds the relay
//! loop and the registry of currency checks.

pub mod currency;
pub mod relay;

pub use currency::CurrencyRegistry;
pub use relay::{MailRelay, MailRelayPorts, MailRelaySettings, Outcome};
pub use shared_domain::port::mail::{
    Claim, CurrencyCheck, CurrencyError, DeliveryFailure, DeliveryKey, FailureReason, LeaseTerms,
    MailDeliveryStore, MailIntent, MailRenderer, MailStoreError, MailTemplate, MailTransport,
    RenderError, RenderedMail, TokenKind, TokenReference,
};
