use std::time::{Duration, SystemTime};

use rstest::rstest;
use shared_domain::{Classified as _, ErrorClass, Uuid};

use super::{
    AccountView, EmailChangeError, EmailChangeRequest, EventsFailed, REQUEST_LIFETIME, RequestKind,
    RequestedChange, Verdict,
};

fn plus(time: SystemTime, by: Duration) -> SystemTime {
    time.checked_add(by).unwrap()
}

fn at(seconds: u64) -> SystemTime {
    plus(SystemTime::UNIX_EPOCH, Duration::from_secs(seconds))
}

fn request(now: SystemTime) -> EmailChangeRequest {
    EmailChangeRequest::issue(
        RequestedChange {
            confirmation_token_hash: "c".repeat(64),
            cancellation_token_hash: "d".repeat(64),
            user_id: Uuid::parse("8be90127-9840-4235-a6da-39b8debfb220").unwrap(),
            old_email: "old@example.com".to_owned(),
            new_email: "new@example.com".to_owned(),
        },
        now,
    )
}

fn view(pending: Option<&str>, taken: bool, now: SystemTime) -> AccountView<'_> {
    AccountView {
        pending_email: pending,
        sequence: 0,
        address_taken: taken,
        now,
    }
}

#[test]
fn a_request_is_valid_for_24_hours_and_keeps_the_time_it_was_made() {
    let made = request(at(1_000));

    assert_eq!(made.created_at, at(1_000));
    assert_eq!(made.expires_at, plus(at(1_000), REQUEST_LIFETIME));
    assert_eq!(made.sequence, 0);
}

#[test]
fn a_request_that_cannot_add_its_lifetime_expires_when_made() {
    let made = request(plus(
        SystemTime::UNIX_EPOCH,
        Duration::from_secs(i64::MAX.unsigned_abs()),
    ));

    assert_eq!(made.expires_at, made.created_at);
}

#[test]
fn the_request_is_valid_at_the_very_instant_it_expires() {
    let made = request(at(0));

    assert!(!made.is_expired(made.expires_at));
    assert!(made.is_expired(plus(made.expires_at, Duration::from_secs(1))));
}

#[rstest]
#[case::confirm(RequestKind::Confirm, Verdict::Apply)]
#[case::cancel(RequestKind::Cancel, Verdict::Apply)]
fn the_pending_address_of_the_request_is_applied(
    #[case] kind: RequestKind,
    #[case] expected: Verdict,
) {
    let made = request(at(0));

    assert_eq!(
        made.verdict(kind, &view(Some("new@example.com"), false, at(10))),
        expected
    );
}

#[rstest]
#[case::confirm(RequestKind::Confirm)]
#[case::cancel(RequestKind::Cancel)]
fn a_request_whose_address_is_not_the_pending_one_is_superseded(#[case] kind: RequestKind) {
    let made = request(at(0));

    assert_eq!(
        made.verdict(kind, &view(Some("other@example.com"), false, at(10))),
        Verdict::Superseded
    );
    assert_eq!(
        made.verdict(kind, &view(None, false, at(10))),
        Verdict::Superseded
    );
}

#[rstest]
#[case::confirm(RequestKind::Confirm)]
#[case::cancel(RequestKind::Cancel)]
fn a_request_older_than_the_counter_of_the_account_is_superseded(#[case] kind: RequestKind) {
    let made = request(at(0));
    let account = AccountView {
        sequence: 1,
        ..view(Some("new@example.com"), false, at(10))
    };

    assert_eq!(made.verdict(kind, &account), Verdict::Superseded);
}

#[test]
fn only_a_confirmation_runs_out_and_the_expiry_comes_before_the_taken_address() {
    let made = request(at(0));
    let late = plus(made.expires_at, Duration::from_secs(1));
    let pending = Some("new@example.com");

    assert_eq!(
        made.verdict(RequestKind::Confirm, &view(pending, true, late)),
        Verdict::Expired
    );
    assert_eq!(
        made.verdict(RequestKind::Cancel, &view(pending, true, late)),
        Verdict::Apply
    );
}

#[test]
fn only_a_confirmation_cares_that_another_account_owns_the_address() {
    let made = request(at(0));
    let pending = Some("new@example.com");

    assert_eq!(
        made.verdict(RequestKind::Confirm, &view(pending, true, at(10))),
        Verdict::Taken
    );
    assert_eq!(
        made.verdict(RequestKind::Cancel, &view(pending, true, at(10))),
        Verdict::Apply
    );
}

#[test]
fn the_errors_are_classified_and_say_what_failed() {
    assert_eq!(
        EmailChangeError::from(EventsFailed).class(),
        ErrorClass::Internal
    );
    assert_eq!(EmailChangeError::Unavailable.class(), ErrorClass::Transient);
    assert_eq!(
        EmailChangeError::from(EventsFailed).to_string(),
        "an event of the e-mail change could not be written"
    );
    assert_eq!(
        EmailChangeError::Unavailable.to_string(),
        "the e-mail change store is unavailable"
    );
}
