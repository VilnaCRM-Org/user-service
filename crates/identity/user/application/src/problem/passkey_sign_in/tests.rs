use std::time::Duration;

use axum::http::header::{RETRY_AFTER, WWW_AUTHENTICATE};
use axum::response::IntoResponse as _;
use rstest::rstest;
use user_domain::passkey::{PasskeyError, PasskeyStoreError};

use super::of_passkey_sign_in;
use crate::command::passkey_sign_in::{PasskeySignInError, PasskeySignInFailure};
use crate::problem::passkey_sign_up::{INVALID_CHALLENGE, INVALID_CREDENTIAL};
use crate::problem::sign_in::{ACCOUNT_LOCKED, TEMPORARILY_UNAVAILABLE};

#[rstest]
#[case(PasskeySignInError::InvalidChallenge, 401, INVALID_CHALLENGE)]
#[case(PasskeySignInError::InvalidCredential, 401, INVALID_CREDENTIAL)]
#[case(PasskeySignInError::CredentialsChanged, 401, "Invalid credentials.")]
#[case(
    PasskeySignInError::Passkey(PasskeyError::Rejected),
    401,
    INVALID_CREDENTIAL
)]
#[case(
    PasskeySignInError::Passkey(PasskeyError::BadRequest(
        "Passkey assertion response is required."
    )),
    400,
    "Passkey assertion response is required."
)]
#[case(
    PasskeySignInError::Locked { retry_after: Duration::from_mins(15) },
    423,
    ACCOUNT_LOCKED
)]
#[case(
    PasskeySignInError::Unavailable { retry_after: Duration::from_secs(5) },
    503,
    TEMPORARILY_UNAVAILABLE
)]
fn a_refusal_keeps_the_status_and_the_message_of_the_php_exception(
    #[case] error: PasskeySignInError,
    #[case] status: u16,
    #[case] detail: &str,
) {
    let rejection = of_passkey_sign_in(error);

    assert_eq!(rejection.problem().status, status);
    assert_eq!(rejection.problem().detail.as_deref(), Some(detail));
    assert_eq!(rejection.into_problem().status, status);
}

#[rstest]
#[case(PasskeySignInError::InvalidChallenge, true, None)]
#[case(PasskeySignInError::InvalidCredential, true, None)]
#[case(
    PasskeySignInError::Locked { retry_after: Duration::from_mins(15) },
    false,
    Some("900")
)]
#[case(
    PasskeySignInError::Unavailable { retry_after: Duration::from_millis(1500) },
    false,
    Some("2")
)]
fn the_headers_follow_the_status(
    #[case] error: PasskeySignInError,
    #[case] bearer: bool,
    #[case] retry_after: Option<&str>,
) {
    let response = of_passkey_sign_in(error).into_response();

    assert_eq!(
        response
            .headers()
            .get(WWW_AUTHENTICATE)
            .map(|value| value.to_str().unwrap()),
        bearer.then_some("Bearer")
    );
    assert_eq!(
        response
            .headers()
            .get(RETRY_AFTER)
            .map(|value| value.to_str().unwrap()),
        retry_after
    );
}

#[rstest]
#[case(PasskeySignInError::Passkey(PasskeyError::Internal))]
#[case(PasskeySignInError::Failed(PasskeySignInFailure::Challenges(PasskeyStoreError)))]
fn a_fault_of_the_service_is_a_500_without_its_cause(#[case] error: PasskeySignInError) {
    let rejection = of_passkey_sign_in(error);

    assert_eq!(rejection.problem().status, 500);
    assert_eq!(rejection.problem().detail, None);
}
