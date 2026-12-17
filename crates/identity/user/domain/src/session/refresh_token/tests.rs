use std::time::{Duration, SystemTime};

use rstest::rstest;

use super::{GRACE_WINDOW, RefreshToken, RevocationReason, RotationOutcome};

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .unwrap()
}

fn token(id: &str) -> RefreshToken {
    RefreshToken::issue(
        id.to_owned(),
        "s1".to_owned(),
        "u1".to_owned(),
        "a".repeat(64),
        at(10_000),
    )
}

fn rotated(id: &str, seconds: u64) -> RefreshToken {
    RefreshToken {
        rotated_at: Some(at(seconds)),
        ..token(id)
    }
}

#[test]
fn an_issued_token_is_unused() {
    let token = token("t1");

    assert!(!token.is_rotated());
    assert!(!token.is_revoked());
    assert!(!token.grace_used);
    assert_eq!(token.session_id, "s1");
    assert_eq!(token.user_id, "u1");
}

#[test]
fn a_token_expires_after_its_last_second_and_not_at_it() {
    let token = token("t1");

    assert!(!token.is_expired(at(10_000)));
    assert!(token.is_expired(at(10_001)));
}

#[rstest]
#[case::at_the_rotation(100, true)]
#[case::at_the_end_of_the_window(160, true)]
#[case::after_the_window(161, false)]
fn the_grace_window_ends_sixty_seconds_after_the_rotation(#[case] now: u64, #[case] within: bool) {
    assert_eq!(
        rotated("t1", 100).is_within_grace_period(at(now), GRACE_WINDOW),
        within
    );
}

#[test]
fn a_token_that_was_not_rotated_is_never_within_a_grace_window() {
    assert!(!token("t1").is_within_grace_period(at(100), GRACE_WINDOW));
}

#[test]
fn a_window_that_ends_after_the_end_of_time_is_not_a_window() {
    let token = RefreshToken {
        rotated_at: Some(at(1)),
        ..token("t1")
    };

    assert!(!token.is_within_grace_period(at(2), Duration::MAX));
}

#[test]
fn an_unused_token_is_rotated() {
    assert_eq!(
        token("t1").assess(&[], at(100), GRACE_WINDOW),
        RotationOutcome::Rotate
    );
}

#[test]
fn a_rotated_token_past_the_window_is_theft() {
    assert_eq!(
        rotated("t1", 100).assess(&[], at(161), GRACE_WINDOW),
        RotationOutcome::Theft(RevocationReason::GracePeriodExpired)
    );
}

#[test]
fn a_rotated_token_inside_the_window_is_accepted_once() {
    let old = rotated("t1", 100);
    let new = token("t2");

    assert_eq!(
        old.assess(&[old.clone(), new], at(110), GRACE_WINDOW),
        RotationOutcome::GraceReuse
    );
}

#[test]
fn a_second_use_of_the_window_is_theft() {
    let old = RefreshToken {
        grace_used: true,
        ..rotated("t1", 100)
    };

    assert_eq!(
        old.assess(&[], at(110), GRACE_WINDOW),
        RotationOutcome::Theft(RevocationReason::DoubleGraceUse)
    );
}

#[test]
fn a_token_that_a_later_rotation_superseded_is_theft_even_when_its_window_is_unused() {
    let old = rotated("t1", 100);
    let later = rotated("t2", 105);

    assert_eq!(
        old.assess(&[old.clone(), later], at(110), GRACE_WINDOW),
        RotationOutcome::Theft(RevocationReason::SupersededRotation)
    );
}

#[rstest]
#[case::an_earlier_rotation(rotated("t2", 90))]
#[case::the_same_instant(rotated("t2", 100))]
#[case::a_revoked_token(RefreshToken { revoked_at: Some(at(106)), ..rotated("t2", 105) })]
#[case::an_unrotated_token(token("t2"))]
fn other_tokens_do_not_supersede_a_token_unless_they_rotated_later_and_live(
    #[case] other: RefreshToken,
) {
    let old = rotated("t1", 100);

    assert_eq!(
        old.assess(&[old.clone(), other], at(110), GRACE_WINDOW),
        RotationOutcome::GraceReuse
    );
}
