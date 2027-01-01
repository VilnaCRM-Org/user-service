//! What the e-mail change flows share: the mails, the links and the error of a presented token.
//!
//! An update that names another address issues two tokens (`EmailChangeRequestedEventSubscriber`):
//! the confirmation token goes to the new address and the cancellation token to the old one, each
//! in a mail of the `confirm` template; the confirmation tells the old address that the account
//! moved (`EmailChangedEventSubscriber`). Each mail is in the language of the request that causes it:
//! the first two in that of the update, the last in that of the confirmation. The tokens travel in
//! the sealed payload of the intent as the `tokenValue` of the text and inside the link; the token
//! reference holds the digest only.

#[cfg(test)]
pub(crate) mod doubles;
pub mod settle;

use std::collections::BTreeMap;

use shared_application::outbox::EnvelopeError;
use shared_domain::port::mail::{DeliveryKey, MailIntent, MailTemplate, TokenKind, TokenReference};
use shared_domain::{Locale, Uuid};
use user_domain::email_change::{EmailChangeError, EventsFailed};
use user_domain::user::{EmailChangeRequested, EmailChanged, UserRepositoryError};

use super::mail_link::MailLink;

/// The delivery key of the mail to the new address.
pub const CONFIRM_SUBSCRIBER: &str = "email_change_requested";

/// The role of the mail that carries the confirmation token.
pub const NEW_ADDRESS_ROLE: &str = "new-address";

/// The role of the mail that carries the cancellation token.
pub const OLD_ADDRESS_ROLE: &str = "old-address";

/// The subscriber of the notice that the account moved.
pub const COMPLETED_SUBSCRIBER: &str = "email_changed";

/// The addresses and the two tokens of a requested change.
#[derive(Debug, Clone, Copy)]
pub struct Tokens<'a> {
    /// The confirmation token, in the clear.
    pub confirmation: &'a str,
    /// The digest of the confirmation token.
    pub confirmation_hash: &'a str,
    /// The cancellation token, in the clear.
    pub cancellation: &'a str,
    /// The digest of the cancellation token.
    pub cancellation_hash: &'a str,
}

/// The addresses of a change.
#[derive(Debug, Clone, Copy)]
pub struct Addresses<'a> {
    /// The address the account has.
    pub old: &'a str,
    /// The address the account moves to.
    pub new: &'a str,
}

fn key(event_id: Uuid, event_type: &str, subscriber: &str, role: &str) -> DeliveryKey {
    DeliveryKey {
        event_id,
        event_type: event_type.to_owned(),
        subscriber: subscriber.to_owned(),
        role: role.to_owned(),
    }
}

fn variables<const N: usize>(pairs: [(&str, String); N]) -> BTreeMap<String, String> {
    pairs
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect()
}

/// The two mails of a requested change: the confirmation to the new address and the notice with
/// the cancellation link to the old one, both in the language `locale`.
#[must_use]
pub fn request_intents(
    event_id: Uuid,
    frontend_base_url: &str,
    addresses: Addresses<'_>,
    tokens: &Tokens<'_>,
    locale: Locale,
) -> Vec<MailIntent> {
    let link = |path, token| MailLink::new(frontend_base_url, path, token, locale);
    vec![
        confirmation_intent(
            event_id,
            link("/email-change/confirm", tokens.confirmation),
            addresses,
            tokens,
        ),
        notice_intent(
            event_id,
            link("/email-change/cancel", tokens.cancellation),
            addresses,
            tokens,
        ),
    ]
}

fn confirmation_intent(
    event_id: Uuid,
    link: MailLink,
    addresses: Addresses<'_>,
    tokens: &Tokens<'_>,
) -> MailIntent {
    MailIntent {
        key: key(
            event_id,
            EmailChangeRequested::EVENT_TYPE,
            CONFIRM_SUBSCRIBER,
            NEW_ADDRESS_ROLE,
        ),
        recipient: addresses.new.to_owned(),
        locale: link.locale(),
        template: MailTemplate::Notice,
        subject_key: "email_change.confirm.subject".to_owned(),
        text_key: "email_change.confirm.text".to_owned(),
        variables: variables([
            ("oldEmail", addresses.old.to_owned()),
            ("confirmUrl", link.into_url()),
            ("tokenValue", tokens.confirmation.to_owned()),
        ]),
        token: Some(TokenReference {
            kind: TokenKind::EmailChangeConfirm,
            hash: tokens.confirmation_hash.to_owned(),
        }),
    }
}

fn notice_intent(
    event_id: Uuid,
    link: MailLink,
    addresses: Addresses<'_>,
    tokens: &Tokens<'_>,
) -> MailIntent {
    MailIntent {
        key: key(
            event_id,
            EmailChangeRequested::EVENT_TYPE,
            CONFIRM_SUBSCRIBER,
            OLD_ADDRESS_ROLE,
        ),
        recipient: addresses.old.to_owned(),
        locale: link.locale(),
        template: MailTemplate::Notice,
        subject_key: "email_change.requested.subject".to_owned(),
        text_key: "email_change.requested.text".to_owned(),
        variables: variables([
            ("newEmail", addresses.new.to_owned()),
            ("cancelUrl", link.into_url()),
            ("tokenValue", tokens.cancellation.to_owned()),
        ]),
        token: Some(TokenReference {
            kind: TokenKind::EmailChangeCancel,
            hash: tokens.cancellation_hash.to_owned(),
        }),
    }
}

/// The notice to the old address that the account moved to the new one, in the language `locale`.
#[must_use]
pub fn completed_intent(event_id: Uuid, addresses: Addresses<'_>, locale: Locale) -> MailIntent {
    MailIntent {
        key: key(
            event_id,
            EmailChanged::EVENT_TYPE,
            COMPLETED_SUBSCRIBER,
            OLD_ADDRESS_ROLE,
        ),
        recipient: addresses.old.to_owned(),
        locale,
        template: MailTemplate::Notice,
        subject_key: "email_change.completed.subject".to_owned(),
        text_key: "email_change.completed.text".to_owned(),
        variables: variables([("newEmail", addresses.new.to_owned())]),
        token: None,
    }
}

/// A presented token was refused or could not be settled.
#[derive(Debug, thiserror::Error)]
pub enum EmailChangeTokenError {
    /// No request has the token, or the account of the request is gone (404).
    #[error("Email change token not found")]
    TokenNotFound,
    /// The request ran out; the pending address was dropped (400).
    #[error("Email change token has expired")]
    TokenExpired,
    /// Another account owns the address; the pending address was dropped (409).
    #[error("the address of the e-mail change is already registered")]
    DuplicateEmail,
    /// A newer request, a withdrawal or a cancellation replaced the request (409).
    #[error("The e-mail change request was superseded")]
    Superseded,
    /// The store could not settle the token.
    #[error("the e-mail change could not be stored")]
    Store(#[source] EmailChangeError),
}

impl EmailChangeTokenError {
    /// The stable code of [`EmailChangeTokenError::TokenNotFound`].
    pub const TOKEN_NOT_FOUND_CODE: &'static str = "EMAIL_CHANGE_TOKEN_NOT_FOUND";
    /// The translation template of [`EmailChangeTokenError::TokenNotFound`].
    pub const TOKEN_NOT_FOUND_TEMPLATE: &'static str = "error.email-change-token-not-found";
    /// The stable code of [`EmailChangeTokenError::TokenExpired`].
    pub const TOKEN_EXPIRED_CODE: &'static str = "EMAIL_CHANGE_TOKEN_EXPIRED";
    /// The translation template of [`EmailChangeTokenError::TokenExpired`].
    pub const TOKEN_EXPIRED_TEMPLATE: &'static str = "error.email-change-token-expired";
    /// The stable code of [`EmailChangeTokenError::DuplicateEmail`].
    pub const DUPLICATE_EMAIL_CODE: &'static str = UserRepositoryError::DUPLICATE_EMAIL_CODE;
    /// The translation template of [`EmailChangeTokenError::DuplicateEmail`].
    pub const DUPLICATE_EMAIL_TEMPLATE: &'static str =
        UserRepositoryError::DUPLICATE_EMAIL_TRANSLATION_TEMPLATE;
    /// The stable code of [`EmailChangeTokenError::Superseded`].
    pub const SUPERSEDED_CODE: &'static str = "EMAIL_CHANGE_SUPERSEDED";
}

/// The failure that the port of the store knows: the cause is dropped, as an event is only ever
/// refused for its time.
#[must_use]
pub const fn unwritable(_error: EnvelopeError) -> EventsFailed {
    EventsFailed
}

#[cfg(test)]
mod tests;
