use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rstest::rstest;
use shared_domain::port::mail::RenderedMail;
use time::OffsetDateTime;

use super::{DateOutOfRange, Sender, compose, encoded_words};

fn mail() -> RenderedMail {
    RenderedMail {
        message_id: "abc123@example.com".to_owned(),
        to: "user@example.com".to_owned(),
        subject: "Confirm your e-mail".to_owned(),
        html: "<p>Привіт</p>".to_owned(),
        text: "Привіт".to_owned(),
    }
}

fn sender() -> Sender {
    Sender::parse("VilnaCRM <noreply@example.com>").unwrap()
}

fn composed(mail: &RenderedMail) -> String {
    let to = mail.to.parse().unwrap();
    let bytes = compose(&sender(), &to, mail, OffsetDateTime::UNIX_EPOCH).unwrap();
    String::from_utf8(bytes).unwrap()
}

#[rstest]
#[case(
    "VilnaCRM <noreply@example.com>",
    Some("VilnaCRM"),
    "noreply@example.com"
)]
#[case(
    "\"Vilna CRM\" <noreply@example.com>",
    Some("Vilna CRM"),
    "noreply@example.com"
)]
#[case("noreply@example.com", None, "noreply@example.com")]
#[case("<noreply@example.com>", None, "noreply@example.com")]
fn a_sender_is_a_name_and_an_address_or_an_address(
    #[case] text: &str,
    #[case] name: Option<&str>,
    #[case] address: &str,
) {
    let sender = Sender::parse(text).unwrap();

    assert_eq!(sender.name.as_deref(), name);
    assert_eq!(sender.address().to_string(), address);
}

#[rstest]
#[case("not an address")]
#[case("Name <not an address>")]
#[case("Name <noreply@example.com")]
#[case("Na\r\nme <noreply@example.com>")]
#[case("")]
fn a_sender_that_is_no_address_is_refused(#[case] text: &str) {
    assert_eq!(Sender::parse(text), None);
}

#[test]
fn the_message_has_the_headers_of_a_multipart_alternative() {
    let message = composed(&mail());

    assert!(message.starts_with("From: \"VilnaCRM\" <noreply@example.com>\r\n"));
    assert!(message.contains("\r\nTo: user@example.com\r\n"));
    assert!(message.contains("\r\nSubject: Confirm your e-mail\r\n"));
    assert!(message.contains("\r\nDate: Thu, 01 Jan 1970 00:00:00 +0000\r\n"));
    assert!(message.contains("\r\nMessage-ID: <abc123@example.com>\r\n"));
    assert!(message.contains("\r\nMIME-Version: 1.0\r\n"));
    assert!(message.contains("multipart/alternative; boundary=\"=_vilnacrm_abc123examplecom\""));
    assert!(message.ends_with("--=_vilnacrm_abc123examplecom--\r\n"));
}

#[test]
fn both_bodies_are_base64_utf8_parts_in_order() {
    let message = composed(&mail());

    let text = message
        .find("Content-Type: text/plain; charset=utf-8")
        .unwrap();
    let html = message
        .find("Content-Type: text/html; charset=utf-8")
        .unwrap();
    assert!(text < html);
    assert!(message.contains(&STANDARD.encode("Привіт")));
    assert!(message.contains(&STANDARD.encode("<p>Привіт</p>")));
    assert_eq!(
        message.matches("Content-Transfer-Encoding: base64").count(),
        2
    );
}

#[test]
fn no_line_of_a_long_body_passes_76_characters() {
    let mut long = mail();
    long.text = "слово ".repeat(400);

    let message = composed(&long);

    assert!(
        message
            .lines()
            .all(|line| line.len() <= 76 || line.starts_with("Content-Type"))
    );
    let encoded: String = message
        .split("Content-Transfer-Encoding: base64\r\n\r\n")
        .nth(1)
        .unwrap()
        .split("\r\n--")
        .next()
        .unwrap()
        .replace("\r\n", "");
    assert_eq!(STANDARD.decode(encoded).unwrap(), long.text.as_bytes());
}

#[test]
fn a_subject_that_is_not_ascii_is_encoded_words_that_decode_to_it() {
    let subject = "Підтвердіть вашу адресу електронної пошти, будь ласка, сьогодні";

    let value = encoded_words(subject);

    let decoded: String = value
        .split("\r\n ")
        .map(|word| {
            let inner = word
                .strip_prefix("=?UTF-8?B?")
                .unwrap()
                .strip_suffix("?=")
                .unwrap();
            String::from_utf8(STANDARD.decode(inner).unwrap()).unwrap()
        })
        .collect();
    assert_eq!(decoded, subject);
    assert!(value.split("\r\n ").all(|word| word.len() <= 75));
    assert!(value.split("\r\n ").count() > 1);
}

#[test]
fn a_line_break_in_a_subject_does_not_end_the_header() {
    let mut hostile = mail();
    hostile.subject = "Hello\r\nBcc: victim@example.com".to_owned();

    let message = composed(&hostile);

    assert!(message.contains("\r\nSubject: Hello  Bcc: victim@example.com\r\n"));
    assert!(!message.contains("\r\nBcc:"));
}

#[test]
fn a_name_that_is_not_ascii_is_encoded_and_a_quote_in_a_name_is_escaped() {
    let accented = Sender::parse("Вільна <noreply@example.com>").unwrap();
    let quoted = Sender::parse("A \"B\" <noreply@example.com>").unwrap();

    assert!(accented.header().starts_with("=?UTF-8?B?"));
    assert_eq!(quoted.header(), "\"A \\\"B\\\"\" <noreply@example.com>");
}

#[test]
fn a_bare_address_is_the_whole_from() {
    assert_eq!(
        Sender::parse("noreply@example.com").unwrap().header(),
        "noreply@example.com"
    );
}

#[test]
fn a_date_out_of_range_is_refused() {
    let to = "user@example.com".parse().unwrap();
    let far = OffsetDateTime::UNIX_EPOCH
        .checked_sub(time::Duration::days(80_000))
        .unwrap();

    assert_eq!(compose(&sender(), &to, &mail(), far), Err(DateOutOfRange));
}
