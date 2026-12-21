use rstest::rstest;
use shared_domain::port::mail::RenderedMail;
use time::OffsetDateTime;

use super::{NotComposable, Sender, compose};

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

    assert_eq!(sender.mailbox.name.as_deref(), name);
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

/// The header block of `message`: the lines before the first empty one, unfolded.
fn headers(message: &str) -> Vec<String> {
    let block = message.split("\r\n\r\n").next().unwrap();
    let mut lines: Vec<String> = Vec::new();
    for line in block.split("\r\n") {
        match (line.starts_with(' '), lines.last_mut()) {
            (true, Some(last)) => last.push_str(line),
            _ => lines.push(line.to_owned()),
        }
    }
    lines
}

fn names(message: &str) -> Vec<String> {
    headers(message)
        .iter()
        .map(|line| line.split(':').next().unwrap().to_owned())
        .collect()
}

#[test]
fn the_message_has_the_headers_of_a_multipart_alternative() {
    let message = composed(&mail());

    let headers = headers(&message);
    assert!(headers.contains(&"From: VilnaCRM <noreply@example.com>".to_owned()));
    assert!(headers.contains(&"To: user@example.com".to_owned()));
    assert!(headers.contains(&"Subject: Confirm your e-mail".to_owned()));
    assert!(headers.contains(&"Date: Thu, 01 Jan 1970 00:00:00 +0000".to_owned()));
    assert!(headers.contains(&"Message-ID: <abc123@example.com>".to_owned()));
    assert!(headers.contains(&"MIME-Version: 1.0".to_owned()));
    assert!(headers.contains(
        &"Content-Type: multipart/alternative; boundary=\"=_vilnacrm_abc123examplecom\"".to_owned()
    ));
    assert!(message.ends_with("--=_vilnacrm_abc123examplecom--\r\n"));
}

#[test]
fn the_same_mail_is_the_same_bytes() {
    assert_eq!(composed(&mail()), composed(&mail()));
}

#[test]
fn both_bodies_are_utf8_parts_in_order() {
    let message = composed(&mail());

    let text = message
        .find("Content-Type: text/plain; charset=utf-8")
        .unwrap();
    let html = message
        .find("Content-Type: text/html; charset=utf-8")
        .unwrap();
    assert!(text < html);
    assert!(message.is_ascii());
}

#[test]
fn a_subject_that_is_not_ascii_is_encoded_words() {
    let mut accented = mail();
    accented.subject = "Підтвердіть вашу адресу електронної пошти, будь ласка, сьогодні".to_owned();

    let message = composed(&accented);

    assert!(message.contains("Subject: =?utf-8?b?"));
    assert!(headers(&message).iter().all(|line| line.is_ascii()));
}

#[rstest]
#[case("Hello\r\nBcc: victim@example.com")]
#[case("Hello\nBcc: victim@example.com")]
#[case("Hello\rBcc: victim@example.com")]
#[case("Hello\r\n\r\nBcc: victim@example.com")]
#[case("\r\nBcc: victim@example.com")]
fn a_line_break_in_a_subject_cannot_start_a_header(#[case] subject: &str) {
    let mut hostile = mail();
    hostile.subject = subject.to_owned();

    let message = composed(&hostile);

    assert!(!message.contains("\nBcc:"));
    assert!(!names(&message).iter().any(|name| name == "Bcc"));
    assert_eq!(names(&message), names(&composed(&mail())));
}

#[rstest]
#[case("Eve\r\nBcc: victim@example.com")]
#[case("Eve\nBcc: victim@example.com")]
fn a_line_break_in_a_sender_name_is_refused_and_cannot_start_a_header(#[case] name: &str) {
    assert_eq!(
        Sender::parse(&format!("{name} <noreply@example.com>")),
        None
    );
}

#[test]
fn a_name_with_a_quote_cannot_close_the_name_early() {
    let quoted = Sender::parse("A \"B\" <noreply@example.com>").unwrap();
    let to = "user@example.com".parse().unwrap();

    let bytes = compose(&quoted, &to, &mail(), OffsetDateTime::UNIX_EPOCH).unwrap();

    let message = String::from_utf8(bytes).unwrap();
    assert!(headers(&message).contains(&"From: \"A \\\"B\\\"\" <noreply@example.com>".to_owned()));
}

#[test]
fn a_name_that_is_not_ascii_is_encoded() {
    let accented = Sender::parse("Вільна <noreply@example.com>").unwrap();
    let to = "user@example.com".parse().unwrap();

    let bytes = compose(&accented, &to, &mail(), OffsetDateTime::UNIX_EPOCH).unwrap();

    let message = String::from_utf8(bytes).unwrap();
    assert!(message.contains("From: =?utf-8?b?"));
}

#[test]
fn a_date_before_the_epoch_is_refused() {
    let far = OffsetDateTime::UNIX_EPOCH
        .checked_sub(time::Duration::days(80_000))
        .unwrap();
    let to = "user@example.com".parse().unwrap();

    assert_eq!(compose(&sender(), &to, &mail(), far), Err(NotComposable));
}
