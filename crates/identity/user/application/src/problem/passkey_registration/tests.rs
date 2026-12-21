use rstest::rstest;
use user_domain::passkey::{PasskeyError, PasskeyEventsFailed, PasskeyStoreError};
use user_domain::user::UserRepositoryError;

use super::{body_rejected, of_passkey_registration};
use crate::command::passkey_registration::{PasskeyRegistrationError, PasskeyRegistrationFailure};
use crate::step_up::StepUpError;

#[rstest]
#[case(PasskeyRegistrationError::Forbidden, 403, "Access Denied.")]
#[case(
    PasskeyRegistrationError::Unauthenticated,
    401,
    "Authentication required."
)]
#[case(
    PasskeyRegistrationError::StepUp(StepUpError::ReauthenticationRequired),
    403,
    "Re-authentication required."
)]
#[case(
    PasskeyRegistrationError::AccountUnconfirmed,
    403,
    "Confirm your e-mail address before you register a passkey."
)]
#[case(
    PasskeyRegistrationError::InvalidChallenge,
    401,
    "Invalid or expired passkey challenge."
)]
#[case(
    PasskeyRegistrationError::CredentialTaken,
    409,
    "Passkey credential is already registered."
)]
#[case(
    PasskeyRegistrationError::Passkey(PasskeyError::Rejected),
    401,
    "Invalid passkey credential."
)]
#[case(
    PasskeyRegistrationError::Passkey(PasskeyError::BadRequest(
        "Invalid passkey credential payload."
    )),
    400,
    "Invalid passkey credential payload."
)]
fn a_refusal_keeps_the_status_and_the_message_of_the_php_exception(
    #[case] error: PasskeyRegistrationError,
    #[case] status: u16,
    #[case] detail: &str,
) {
    let rejection = of_passkey_registration(error);

    assert_eq!(rejection.problem().status, status);
    assert_eq!(rejection.into_problem().detail.as_deref(), Some(detail));
}

#[test]
fn an_unconfirmed_account_has_the_stable_error_code() {
    let rejection = of_passkey_registration(PasskeyRegistrationError::AccountUnconfirmed);

    assert_eq!(rejection.into_problem().code(), Some("account_unconfirmed"));
}

#[rstest]
#[case(PasskeyRegistrationError::Passkey(PasskeyError::Internal))]
#[case(PasskeyRegistrationError::Failed(PasskeyRegistrationFailure::Users(
    UserRepositoryError::Unavailable
)))]
#[case(PasskeyRegistrationError::Failed(PasskeyRegistrationFailure::Store(PasskeyStoreError)))]
#[case(PasskeyRegistrationError::Failed(PasskeyRegistrationFailure::Events(PasskeyEventsFailed)))]
#[case(PasskeyRegistrationError::Failed(PasskeyRegistrationFailure::Options("x".to_owned())))]
fn a_failure_of_a_dependency_is_a_500(#[case] error: PasskeyRegistrationError) {
    assert_eq!(of_passkey_registration(error).problem().status, 500);
}

#[test]
fn a_body_on_the_options_request_is_a_400_with_the_php_message() {
    let rejection = body_rejected();

    assert_eq!(rejection.problem().status, 400);
    assert_eq!(
        rejection.problem().detail.as_deref(),
        Some("This operation does not accept request body content.")
    );
}
