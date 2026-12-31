use shared_domain::port::mail::{MailTemplate, TokenKind};
use shared_domain::{Locale, Uuid};

use super::{confirmation_intent, confirmation_link};
use crate::command::mail_link::MailLink;

#[test]
fn the_link_is_the_confirmation_page_of_the_frontend() {
    assert_eq!(
        confirmation_link("https://app.example.com/", "abc", Locale::Uk),
        MailLink {
            url: "https://app.example.com/confirm-email?token=abc&lang=uk".to_owned(),
            locale: Locale::Uk,
        }
    );
}

#[test]
fn the_intent_names_the_event_the_recipient_and_the_token_digest() {
    let event_id = Uuid::parse("00000000-0000-0000-0000-000000000009").unwrap();
    let intent = confirmation_intent(
        event_id,
        "a@b.co",
        confirmation_link("https://x", "t", Locale::Uk),
        "d".repeat(64),
    );
    assert_eq!(intent.key.event_id, event_id);
    assert_eq!(intent.key.event_type, "user.registered");
    assert_eq!(intent.key.subscriber, "confirmation_email");
    assert_eq!(intent.key.role, "recipient");
    assert_eq!(intent.recipient, "a@b.co");
    assert_eq!(intent.locale, Locale::Uk);
    assert_eq!(intent.template, MailTemplate::EmailConfirmation);
    assert_eq!(intent.subject_key, "email.confirm.subject");
    assert_eq!(intent.text_key, "email.confirm.text");
    assert_eq!(
        intent.variables.get("confirmationUrl").map(String::as_str),
        Some("https://x/confirm-email?token=t&lang=uk")
    );
    let token = intent.token.unwrap();
    assert_eq!(token.kind, TokenKind::Confirmation);
    assert_eq!(token.hash, "d".repeat(64));
}
