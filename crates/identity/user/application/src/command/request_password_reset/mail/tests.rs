use shared_domain::port::mail::{MailTemplate, TokenKind};
use shared_domain::{Locale, Uuid};

use super::{reset_intent, reset_link};
use crate::command::mail_link::MailLink;

#[test]
fn the_link_is_the_reset_page_of_the_frontend() {
    assert_eq!(
        reset_link("https://app.example.com/", "abc", Locale::Uk),
        MailLink {
            url: "https://app.example.com/password-reset?token=abc&lang=uk".to_owned(),
            locale: Locale::Uk,
        }
    );
}

#[test]
fn the_intent_names_the_event_the_recipient_the_text_values_and_the_token_digest() {
    let event_id = Uuid::parse("00000000-0000-0000-0000-000000000009").unwrap();

    let intent = reset_intent(
        event_id,
        "a@b.co",
        "secret",
        reset_link("https://x", "secret", Locale::Uk),
        "d".repeat(64),
    );

    assert_eq!(intent.key.event_id, event_id);
    assert_eq!(intent.key.event_type, "user.password_reset_email_sent");
    assert_eq!(intent.key.subscriber, "password_reset_email");
    assert_eq!(intent.key.role, "recipient");
    assert_eq!(intent.recipient, "a@b.co");
    assert_eq!(intent.locale, Locale::Uk);
    assert_eq!(intent.template, MailTemplate::PasswordReset);
    assert_eq!(intent.subject_key, "email.password_reset.subject");
    assert_eq!(intent.text_key, "email.password_reset.text");
    assert_eq!(&intent.variables["tokenValue"], "secret");
    assert_eq!(&intent.variables["token"], "secret");
    assert_eq!(
        &intent.variables["resetUrl"],
        "https://x/password-reset?token=secret&lang=uk"
    );
    let token = intent.token.unwrap();
    assert_eq!(token.kind, TokenKind::PasswordReset);
    assert_eq!(token.hash, "d".repeat(64));
}
