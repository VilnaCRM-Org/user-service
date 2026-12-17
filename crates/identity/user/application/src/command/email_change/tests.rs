use shared_domain::Uuid;
use shared_domain::port::mail::{MailTemplate, TokenKind};
use user_domain::email_change::{EmailChangeError, EventsFailed};

use super::{
    Addresses, EmailChangeTokenError, Tokens, completed_intent, request_intents, token_url,
    unwritable,
};

const EVENT: &str = "8be90127-9840-4235-a6da-39b8debfb001";
const ADDRESSES: Addresses<'static> = Addresses {
    old: "old@example.com",
    new: "new@example.com",
};
const TOKENS: Tokens<'static> = Tokens {
    confirmation: "confirm-token",
    confirmation_hash: "confirm-digest",
    cancellation: "cancel-token",
    cancellation_hash: "cancel-digest",
};

fn event_id() -> Uuid {
    Uuid::parse(EVENT).unwrap()
}

#[test]
fn the_link_is_the_page_of_the_frontend_with_the_token() {
    assert_eq!(
        token_url("https://app.example.com/", "/email-change/confirm", "abc"),
        "https://app.example.com/email-change/confirm?token=abc"
    );
    assert_eq!(
        token_url("https://app.example.com", "/email-change/cancel", "abc"),
        "https://app.example.com/email-change/cancel?token=abc"
    );
}

#[test]
fn the_confirmation_mail_goes_to_the_new_address_with_the_confirmation_token() {
    let mails = request_intents(event_id(), "https://app.example.com", ADDRESSES, &TOKENS);
    let mail = &mails[0];

    assert_eq!(mail.recipient, "new@example.com");
    assert_eq!(mail.template, MailTemplate::Notice);
    assert_eq!(mail.subject_key, "email_change.confirm.subject");
    assert_eq!(mail.text_key, "email_change.confirm.text");
    assert_eq!(mail.key.event_type, "email.change_requested");
    assert_eq!(mail.key.subscriber, "email_change_requested");
    assert_eq!(mail.key.role, "new-address");
    assert_eq!(mail.key.event_id, event_id());
    assert_eq!(mail.variables["oldEmail"], "old@example.com");
    assert_eq!(mail.variables["tokenValue"], "confirm-token");
    assert_eq!(
        mail.variables["confirmUrl"],
        "https://app.example.com/email-change/confirm?token=confirm-token"
    );
    let token = mail.token.as_ref().unwrap();
    assert_eq!(token.kind, TokenKind::EmailChangeConfirm);
    assert_eq!(token.hash, "confirm-digest");
}

#[test]
fn the_notice_goes_to_the_old_address_with_the_cancellation_token() {
    let mails = request_intents(event_id(), "https://app.example.com", ADDRESSES, &TOKENS);
    let mail = &mails[1];

    assert_eq!(mails.len(), 2);
    assert_eq!(mail.recipient, "old@example.com");
    assert_eq!(mail.subject_key, "email_change.requested.subject");
    assert_eq!(mail.text_key, "email_change.requested.text");
    assert_eq!(mail.key.role, "old-address");
    assert_eq!(mail.variables["newEmail"], "new@example.com");
    assert_eq!(mail.variables["tokenValue"], "cancel-token");
    assert_eq!(
        mail.variables["cancelUrl"],
        "https://app.example.com/email-change/cancel?token=cancel-token"
    );
    let token = mail.token.as_ref().unwrap();
    assert_eq!(token.kind, TokenKind::EmailChangeCancel);
    assert_eq!(token.hash, "cancel-digest");
}

#[test]
fn the_two_mails_of_a_request_have_different_delivery_keys() {
    let mails = request_intents(event_id(), "https://app.example.com", ADDRESSES, &TOKENS);

    assert_ne!(mails[0].key, mails[1].key);
}

#[test]
fn the_completion_notice_goes_to_the_old_address_without_a_token() {
    let mail = completed_intent(event_id(), ADDRESSES);

    assert_eq!(mail.recipient, "old@example.com");
    assert_eq!(mail.template, MailTemplate::Notice);
    assert_eq!(mail.subject_key, "email_change.completed.subject");
    assert_eq!(mail.text_key, "email_change.completed.text");
    assert_eq!(mail.key.event_type, "email.changed");
    assert_eq!(mail.key.subscriber, "email_changed");
    assert_eq!(mail.variables["newEmail"], "new@example.com");
    assert!(mail.token.is_none());
}

#[test]
fn the_errors_say_what_failed_and_carry_the_php_codes() {
    assert_eq!(
        EmailChangeTokenError::TokenNotFound.to_string(),
        "Email change token not found"
    );
    assert_eq!(
        EmailChangeTokenError::TokenExpired.to_string(),
        "Email change token has expired"
    );
    assert_eq!(
        EmailChangeTokenError::DuplicateEmail.to_string(),
        "the address of the e-mail change is already registered"
    );
    assert_eq!(
        EmailChangeTokenError::Superseded.to_string(),
        "The e-mail change request was superseded"
    );
    assert_eq!(
        EmailChangeTokenError::Store(EmailChangeError::Unavailable).to_string(),
        "the e-mail change could not be stored"
    );
    assert_eq!(
        EmailChangeTokenError::TOKEN_NOT_FOUND_CODE,
        "EMAIL_CHANGE_TOKEN_NOT_FOUND"
    );
    assert_eq!(
        EmailChangeTokenError::TOKEN_EXPIRED_CODE,
        "EMAIL_CHANGE_TOKEN_EXPIRED"
    );
    assert_eq!(
        EmailChangeTokenError::DUPLICATE_EMAIL_CODE,
        "EMAIL_ALREADY_REGISTERED"
    );
}

#[test]
fn an_unwritable_event_is_the_failure_of_the_port() {
    let error = shared_application::outbox::EnvelopeError::InvalidType;

    assert_eq!(unwritable(error), EventsFailed);
}
