//! The reset mail of a request, as a durable intent.

use std::collections::BTreeMap;

use shared_domain::port::mail::{DeliveryKey, MailIntent, MailTemplate, TokenKind, TokenReference};
use shared_domain::{Locale, Uuid};
use user_domain::password_reset::PasswordResetEmailSent;

/// The subscriber of the delivery key: the reset mail of `user.password_reset_email_sent`.
pub const SUBSCRIBER: &str = "password_reset_email";

/// The role of the delivery key: the mail to the owner of the account.
pub const ROLE: &str = "recipient";

/// The catalogue key of the subject.
pub const SUBJECT_KEY: &str = "email.password_reset.subject";

/// The catalogue key of the plain-text body.
pub const TEXT_KEY: &str = "email.password_reset.text";

/// The link of the mail: the frontend page that resets the password with `token`.
#[must_use]
pub fn reset_url(frontend_base_url: &str, token: &str) -> String {
    format!(
        "{}/password-reset?token={token}",
        frontend_base_url.trim_end_matches('/')
    )
}

/// The intent of the reset mail to `recipient`.
///
/// The mail is in English: the PHP mail was built by a worker that has no request, so it always
/// used the default locale. The token travels in the sealed payload as the `tokenValue` of the
/// text, the `token` of the template and inside the link; the token reference holds the digest
/// only.
#[must_use]
pub fn reset_intent(
    event_id: Uuid,
    recipient: &str,
    token: &str,
    url: String,
    token_hash: String,
) -> MailIntent {
    MailIntent {
        key: DeliveryKey {
            event_id,
            event_type: PasswordResetEmailSent::EVENT_TYPE.to_owned(),
            subscriber: SUBSCRIBER.to_owned(),
            role: ROLE.to_owned(),
        },
        recipient: recipient.to_owned(),
        locale: Locale::En,
        template: MailTemplate::PasswordReset,
        subject_key: SUBJECT_KEY.to_owned(),
        text_key: TEXT_KEY.to_owned(),
        variables: BTreeMap::from([
            ("tokenValue".to_owned(), token.to_owned()),
            ("token".to_owned(), token.to_owned()),
            ("resetUrl".to_owned(), url),
        ]),
        token: Some(TokenReference {
            kind: TokenKind::PasswordReset,
            hash: token_hash,
        }),
    }
}

#[cfg(test)]
mod tests;
