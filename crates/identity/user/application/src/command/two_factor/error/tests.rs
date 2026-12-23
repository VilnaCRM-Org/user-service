use shared_application::outbox::EnvelopeError;
use user_domain::credential::{CipherError, HashingFailed};
use user_domain::session::SessionStoreError;
use user_domain::two_factor::{EnrollmentError, TwoFactorStoreError};
use user_domain::user::UserRepositoryError;

use super::{TwoFactorError, TwoFactorFailure};

#[test]
fn the_messages_are_the_ones_of_the_php_service() {
    for (error, message) in [
        (
            TwoFactorError::AuthenticationRequired,
            "Authentication required.",
        ),
        (TwoFactorError::AccessDenied, "Access Denied."),
        (
            TwoFactorError::AlreadyEnabled,
            "Two-factor authentication is already enabled.",
        ),
        (
            TwoFactorError::NotEnabled,
            "Two-factor authentication is not enabled.",
        ),
        (
            TwoFactorError::SetupNotInitiated,
            "Two-factor setup not initiated.",
        ),
        (TwoFactorError::CodeInvalid, "Invalid two-factor code."),
        (
            TwoFactorError::ReauthenticationRequired,
            "Re-authentication required.",
        ),
    ] {
        assert_eq!(error.to_string(), message);
    }
}

#[test]
fn the_codes_are_stable() {
    assert_eq!(
        TwoFactorError::ALREADY_ENABLED_CODE,
        "TWO_FACTOR_ALREADY_ENABLED"
    );
    assert_eq!(TwoFactorError::NOT_ENABLED_CODE, "TWO_FACTOR_NOT_ENABLED");
    assert_eq!(
        TwoFactorError::SETUP_NOT_INITIATED_CODE,
        "TWO_FACTOR_SETUP_NOT_INITIATED"
    );
    assert_eq!(TwoFactorError::CODE_INVALID_CODE, "TWO_FACTOR_CODE_INVALID");
    assert_eq!(
        TwoFactorError::REAUTHENTICATION_REQUIRED_CODE,
        "REAUTHENTICATION_REQUIRED"
    );
}

#[test]
fn every_failure_of_a_port_becomes_a_failed_use_case() {
    let failures = [
        (
            TwoFactorError::from(UserRepositoryError::Unavailable),
            "the user store failed",
        ),
        (
            TwoFactorError::from(TwoFactorStoreError),
            "the two-factor store failed",
        ),
        (
            TwoFactorError::from(SessionStoreError),
            "the session store failed",
        ),
        (
            TwoFactorError::from(HashingFailed {
                reason: "x".to_owned(),
            }),
            "the recovery-code hasher failed",
        ),
        (
            TwoFactorError::from(CipherError::InvalidKey),
            "the secret could not be encrypted",
        ),
        (
            TwoFactorError::from(EnrollmentError::Unavailable),
            "the change could not be stored",
        ),
        (
            TwoFactorError::from(EnvelopeError::InvalidType),
            "an event could not be written",
        ),
    ];

    for (error, cause) in failures {
        let TwoFactorError::Failed(failure) = error else {
            panic!("not a failure: {error}");
        };
        assert_eq!(failure.to_string(), cause);
        assert!(matches!(
            failure,
            TwoFactorFailure::Users(_)
                | TwoFactorFailure::Store(_)
                | TwoFactorFailure::Sessions(_)
                | TwoFactorFailure::Hashing(_)
                | TwoFactorFailure::Cipher(_)
                | TwoFactorFailure::Enrollment(_)
                | TwoFactorFailure::Event(_)
        ));
    }
}

#[test]
fn a_busy_hasher_is_a_retryable_error_and_a_failed_one_is_not() {
    assert!(matches!(
        TwoFactorError::from(HashingFailed::busy()),
        TwoFactorError::Unavailable { retry_after } if retry_after == std::time::Duration::from_secs(1)
    ));
    assert!(matches!(
        TwoFactorError::from(HashingFailed {
            reason: "x".to_owned()
        }),
        TwoFactorError::Failed(TwoFactorFailure::Hashing(_))
    ));
}

#[test]
fn a_reset_that_runs_beside_an_enrolment_asks_to_sign_in_again() {
    assert!(matches!(
        TwoFactorError::from(EnrollmentError::CredentialsChanged),
        TwoFactorError::AuthenticationRequired
    ));
}

#[test]
fn recovery_codes_for_a_factor_that_was_turned_off_are_refused_as_not_enabled() {
    assert!(matches!(
        TwoFactorError::from(EnrollmentError::NotEnabled),
        TwoFactorError::NotEnabled
    ));
}
