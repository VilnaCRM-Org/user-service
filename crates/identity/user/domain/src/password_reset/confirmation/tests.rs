use std::any::Any;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use rstest::rstest;
use shared_domain::{Classified as _, ErrorClass, Uuid};

use super::{
    ConfirmationError, PasswordResetConfirmation, REVOCATION_REASON, ResetTransaction,
    TokenRefusal, check,
};
use crate::password_reset::PasswordResetToken;
use crate::session::RevocationReason;
use crate::user::{User, UserRecord};

fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(1_000_000))
        .unwrap()
}

fn token() -> PasswordResetToken {
    PasswordResetToken::issue(
        "a".repeat(64),
        Uuid::from_uuid(uuid::Uuid::from_u128(7)),
        now(),
        Duration::from_hours(1),
    )
}

fn at(offset: Duration) -> SystemTime {
    now().checked_add(offset).unwrap()
}

#[test]
fn a_token_that_exists_is_unused_and_not_expired_is_accepted() {
    assert_eq!(
        check(Some(token()), at(Duration::from_secs(10))),
        Ok(token())
    );
}

#[test]
fn a_token_is_still_valid_at_the_instant_it_expires() {
    assert_eq!(
        check(Some(token()), at(Duration::from_hours(1))),
        Ok(token())
    );
}

#[test]
fn no_token_is_not_found() {
    assert_eq!(check(None, now()), Err(TokenRefusal::NotFound));
}

#[test]
fn a_token_past_its_end_is_expired() {
    let late = at(Duration::from_hours(1) + Duration::from_nanos(1));

    assert_eq!(check(Some(token()), late), Err(TokenRefusal::Expired));
}

#[test]
fn a_used_token_is_already_used() {
    let mut used = token();
    used.mark_used();

    assert_eq!(check(Some(used), now()), Err(TokenRefusal::AlreadyUsed));
}

#[test]
fn a_token_that_is_expired_and_used_is_refused_as_expired_as_in_php() {
    let mut used = token();
    used.mark_used();

    assert_eq!(
        check(Some(used), at(Duration::from_hours(2))),
        Err(TokenRefusal::Expired)
    );
}

#[rstest]
#[case(TokenRefusal::NotFound, "Password reset token not found")]
#[case(TokenRefusal::Expired, "Password reset token has expired")]
#[case(
    TokenRefusal::AlreadyUsed,
    "Password reset token has already been used"
)]
fn a_refusal_carries_the_php_message(#[case] refusal: TokenRefusal, #[case] message: &str) {
    assert_eq!(refusal.to_string(), message);
}

#[rstest]
#[case(
    ConfirmationError::Refused(TokenRefusal::NotFound),
    ErrorClass::NotFound
)]
#[case(
    ConfirmationError::Refused(TokenRefusal::Expired),
    ErrorClass::Validation
)]
#[case(
    ConfirmationError::Refused(TokenRefusal::AlreadyUsed),
    ErrorClass::Validation
)]
#[case(ConfirmationError::UserGone, ErrorClass::NotFound)]
#[case(ConfirmationError::Unavailable, ErrorClass::Transient)]
#[case(ConfirmationError::Hook("failed".into()), ErrorClass::Transient)]
fn a_failure_is_classified(#[case] error: ConfirmationError, #[case] class: ErrorClass) {
    assert_eq!(error.class(), class);
}

#[test]
fn the_confirmation_revokes_with_the_reason_of_a_password_reset() {
    assert_eq!(REVOCATION_REASON, RevocationReason::PasswordReset);
}

struct Transaction(u8);

impl ResetTransaction for Transaction {
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[test]
fn a_hook_reaches_the_concrete_transaction_of_its_adapter_and_no_other() {
    let mut transaction = Transaction(7);
    let erased: &mut dyn ResetTransaction = &mut transaction;

    assert_eq!(
        erased.as_any_mut().downcast_mut::<Transaction>().unwrap().0,
        7
    );
    assert!(erased.as_any_mut().downcast_mut::<String>().is_none());
}

#[test]
fn the_debug_form_of_a_confirmation_names_the_user_and_hides_the_rest() {
    let id = uuid::Uuid::from_u128(5);
    let confirmation = PasswordResetConfirmation {
        token_hash: "secret-digest".to_owned(),
        user: User::restore(UserRecord {
            id: Uuid::from_uuid(id),
            email: "a@b.co".to_owned(),
            initials: "A".to_owned(),
            password_hash: "secret-hash".to_owned(),
            confirmed: true,
            two_factor_enabled: false,
            two_factor_secret: None,
            last_accepted_totp_timestep: None,
            has_password: Some(true),
            pending_email: None,
            avatar_key: None,
        }),
        now: now(),
        revocation: Arc::new(|_count| Err("unused".into())),
        outbox: Vec::new(),
        mails: Vec::new(),
    };

    let text = format!("{confirmation:?}");

    assert!(text.contains(&id.to_string()));
    assert!(!text.contains("secret"));
}
