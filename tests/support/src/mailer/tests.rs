use std::collections::BTreeMap;
use std::sync::Arc;

use super::{CapturedMail, FakeMailer, Unavailable};

fn mail(to: &str, template: &str, token: Option<&str>) -> CapturedMail {
    CapturedMail {
        to: to.to_owned(),
        template: template.to_owned(),
        variables: token.map_or_else(BTreeMap::new, |token| {
            BTreeMap::from([("token".to_owned(), token.to_owned())])
        }),
    }
}

#[test]
fn messages_are_captured_in_the_order_sent() {
    let mailer = FakeMailer::new();

    mailer
        .send(mail("a@example.com", "confirm", Some("one")))
        .unwrap();
    mailer
        .send(mail("b@example.com", "reset", Some("two")))
        .unwrap();

    let sent = mailer.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].template, "confirm");
    assert_eq!(sent[1].to, "b@example.com");
}

#[test]
fn messages_are_found_by_recipient() {
    let mailer = FakeMailer::default();
    mailer.send(mail("a@example.com", "confirm", None)).unwrap();
    mailer.send(mail("b@example.com", "confirm", None)).unwrap();

    assert_eq!(mailer.sent_to("a@example.com").len(), 1);
    assert_eq!(mailer.sent_to("c@example.com").len(), 0);
}

#[test]
fn the_token_is_the_latest_one_of_the_recipient() {
    let mailer = FakeMailer::new();
    mailer
        .send(mail("a@example.com", "confirm", Some("first")))
        .unwrap();
    mailer
        .send(mail("a@example.com", "confirm", Some("second")))
        .unwrap();
    mailer.send(mail("a@example.com", "notice", None)).unwrap();

    assert_eq!(mailer.token_for("a@example.com").as_deref(), Some("second"));
    assert_eq!(mailer.token_for("b@example.com"), None);
}

#[test]
fn a_failing_mailer_refuses_and_captures_nothing() {
    let mailer = FakeMailer::failing();

    assert_eq!(
        mailer.send(mail("a@example.com", "confirm", None)),
        Err(Unavailable)
    );
    assert_eq!(mailer.sent().len(), 0);
    assert_eq!(Unavailable.to_string(), "the mail relay is unavailable");
}

#[test]
fn a_poisoned_mailer_still_works() {
    let mailer = Arc::new(FakeMailer::new());
    let poisoner = Arc::clone(&mailer);
    let joined = std::thread::spawn(move || {
        let _guard = poisoner.sent.lock().unwrap();
        panic!("poison");
    })
    .join();
    assert!(joined.is_err());

    mailer.send(mail("a@example.com", "confirm", None)).unwrap();

    assert_eq!(mailer.sent().len(), 1);
}
