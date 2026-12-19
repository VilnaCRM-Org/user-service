use std::collections::BTreeMap;

use shared_domain::i18n::Locale;
use shared_domain::port::mail::{DeliveryKey, MailIntent, MailTemplate, TokenKind, TokenReference};
use shared_domain::value_object::uuid::Uuid;

use super::{PayloadError, associated_data, decode, encode, message_id};

fn key(role: &str) -> DeliveryKey {
    DeliveryKey {
        event_id: Uuid::from_uuid(uuid::Uuid::from_u128(7)),
        event_type: "UserRegistered".to_owned(),
        subscriber: "confirmation".to_owned(),
        role: role.to_owned(),
    }
}

fn intent() -> MailIntent {
    MailIntent {
        key: key("primary"),
        recipient: "user@example.com".to_owned(),
        locale: Locale::Uk,
        template: MailTemplate::PasswordReset,
        subject_key: "email.password_reset.subject".to_owned(),
        text_key: "email.password_reset.text".to_owned(),
        variables: BTreeMap::from([("token".to_owned(), "abc".to_owned())]),
        token: Some(TokenReference {
            kind: TokenKind::PasswordReset,
            hash: "ab".repeat(32),
        }),
    }
}

#[test]
fn an_intent_survives_the_round_trip_through_its_payload() {
    let original = intent();

    let decoded = decode(
        &encode(&original),
        original.key.clone(),
        original.token.clone(),
    );

    assert_eq!(decoded, Ok(original));
}

#[test]
fn the_message_id_is_the_same_for_the_same_delivery_and_differs_between_deliveries() {
    let first = message_id(&key("primary"), "example.com");

    assert_eq!(first, message_id(&key("primary"), "example.com"));
    assert_ne!(first, message_id(&key("notice"), "example.com"));
    assert!(first.ends_with("@example.com"));
    assert_eq!(first.len(), 32 + "@example.com".len());
}

#[test]
fn the_message_id_is_the_lowercase_hex_of_the_first_half_of_the_digest_of_the_identity() {
    use std::fmt::Write as _;

    use sha2::{Digest as _, Sha256};

    let digest = Sha256::digest(associated_data(&key("primary")));
    let expected = digest
        .iter()
        .take(16)
        .fold(String::new(), |mut text, byte| {
            write!(text, "{byte:02x}").unwrap();
            text
        });

    assert_eq!(
        message_id(&key("primary"), "example.com"),
        format!("{expected}@example.com")
    );
}

#[test]
fn the_associated_data_names_the_four_parts_of_the_identity() {
    assert_eq!(
        String::from_utf8(associated_data(&key("primary"))).unwrap(),
        "00000000-0000-0000-0000-000000000007|UserRegistered|confirmation|primary"
    );
}

#[test]
fn a_payload_with_a_missing_or_wrong_field_is_refused() {
    let broken = [
        "not json",
        "{}",
        r#"{"recipient":"a@b.c","locale":"xx","template":"confirm","subject_key":"s","text_key":"t","variables":{}}"#,
        r#"{"recipient":"a@b.c","locale":"en","template":"nope","subject_key":"s","text_key":"t","variables":{}}"#,
        r#"{"recipient":"a@b.c","locale":"en","template":"confirm","subject_key":"s","text_key":"t"}"#,
        r#"{"recipient":"a@b.c","locale":"en","template":"confirm","subject_key":"s","text_key":"t","variables":{"n":1}}"#,
    ];

    for payload in broken {
        assert_eq!(
            decode(payload.as_bytes(), key("primary"), None),
            Err(PayloadError),
            "{payload}"
        );
    }
}
