use shared_domain::{Classified as _, ErrorClass};

use super::{EnrollmentError, EventsFailed};

#[test]
fn a_failed_event_is_an_internal_error_and_a_failed_store_a_transient_one() {
    assert_eq!(
        EnrollmentError::from(EventsFailed).class(),
        ErrorClass::Internal
    );
    assert_eq!(EnrollmentError::Unavailable.class(), ErrorClass::Transient);
}

#[test]
fn a_confirmation_that_lost_the_race_is_a_conflict() {
    assert_eq!(
        EnrollmentError::AlreadyEnabled.class(),
        ErrorClass::Conflict
    );
    assert_eq!(
        EnrollmentError::AlreadyEnabled.to_string(),
        "two-factor authentication is already enabled"
    );
}

#[test]
fn the_errors_say_what_failed_without_a_cause() {
    assert_eq!(
        EnrollmentError::from(EventsFailed).to_string(),
        "an event of the two-factor change could not be written"
    );
    assert_eq!(
        EnrollmentError::Unavailable.to_string(),
        "the two-factor enrollment store is unavailable"
    );
}

#[test]
fn a_changed_password_is_a_conflict_that_names_no_account() {
    let error = EnrollmentError::CredentialsChanged;

    assert_eq!(error.class(), ErrorClass::Conflict);
    assert_eq!(
        error.to_string(),
        "the password of the account changed during the two-factor change"
    );
}
