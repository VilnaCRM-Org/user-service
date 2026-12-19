//! The confirmation mail of a registration, as a durable intent.

use std::collections::BTreeMap;

use shared_domain::port::mail::{DeliveryKey, MailIntent, MailTemplate, TokenKind, TokenReference};
use shared_domain::{Locale, Uuid};
use user_domain::user::UserRegistered;

/// The subscriber of the delivery key: the confirmation mail of `user.registered`.
pub const SUBSCRIBER: &str = "confirmation_email";

/// The role of the delivery key: the mail to the new user.
pub const ROLE: &str = "recipient";

/// The catalogue key of the subject.
pub const SUBJECT_KEY: &str = "email.confirm.subject";

/// The catalogue key of the plain-text body.
pub const TEXT_KEY: &str = "email.confirm.text";

/// The link of the mail: the frontend page that confirms `token`.
#[must_use]
pub fn confirmation_url(frontend_base_url: &str, token: &str) -> String {
    format!(
        "{}/confirm-email?token={token}",
        frontend_base_url.trim_end_matches('/')
    )
}

/// The intent of the confirmation mail to `recipient`.
///
/// The mail is in English: the PHP mail was built by a worker that has no request, so it always
/// used the default locale. The token travels in the link, which the store seals; the token
/// reference holds the digest only.
#[must_use]
pub fn confirmation_intent(
    event_id: Uuid,
    recipient: &str,
    url: String,
    token_hash: String,
) -> MailIntent {
    MailIntent {
        key: DeliveryKey {
            event_id,
            event_type: UserRegistered::EVENT_TYPE.to_owned(),
            subscriber: SUBSCRIBER.to_owned(),
            role: ROLE.to_owned(),
        },
        recipient: recipient.to_owned(),
        locale: Locale::En,
        template: MailTemplate::EmailConfirmation,
        subject_key: SUBJECT_KEY.to_owned(),
        text_key: TEXT_KEY.to_owned(),
        variables: BTreeMap::from([("confirmationUrl".to_owned(), url)]),
        token: Some(TokenReference {
            kind: TokenKind::Confirmation,
            hash: token_hash,
        }),
    }
}

#[cfg(test)]
mod tests;
