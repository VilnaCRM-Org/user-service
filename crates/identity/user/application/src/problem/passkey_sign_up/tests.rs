use axum::http::header::WWW_AUTHENTICATE;
use axum::response::IntoResponse as _;
use rstest::rstest;
use user_domain::credential::HashingFailed;
use user_domain::passkey::{PasskeyError, PasskeySignUpStoreError, PasskeyStoreError};
use user_domain::user::UserRepositoryError;

use super::{
    CREDENTIAL_TAKEN, EMAIL_TAKEN, INVALID_CHALLENGE, INVALID_CREDENTIAL, of_passkey_sign_up,
};
use crate::command::passkey_sign_up::{PasskeySignUpError, PasskeySignUpFailure};

#[rstest]
#[case(PasskeySignUpError::EmailTaken, 409, EMAIL_TAKEN)]
#[case(PasskeySignUpError::CredentialTaken, 409, CREDENTIAL_TAKEN)]
#[case(PasskeySignUpError::InvalidChallenge, 401, INVALID_CHALLENGE)]
#[case(
    PasskeySignUpError::Passkey(PasskeyError::Rejected),
    401,
    INVALID_CREDENTIAL
)]
#[case(
    PasskeySignUpError::Passkey(PasskeyError::BadRequest("Invalid passkey credential payload.")),
    400,
    "Invalid passkey credential payload."
)]
fn a_refusal_keeps_the_status_and_the_message_of_the_php_exception(
    #[case] error: PasskeySignUpError,
    #[case] status: u16,
    #[case] detail: &str,
) {
    let rejection = of_passkey_sign_up(error);

    assert_eq!(rejection.problem().status, status);
    assert_eq!(rejection.problem().detail.as_deref(), Some(detail));
    assert_eq!(rejection.into_problem().status, status);
}

#[rstest]
#[case(PasskeySignUpError::InvalidChallenge, true)]
#[case(PasskeySignUpError::Passkey(PasskeyError::Rejected), true)]
#[case(PasskeySignUpError::EmailTaken, false)]
#[case(PasskeySignUpError::Passkey(PasskeyError::BadRequest("x")), false)]
fn only_a_401_carries_the_bearer_challenge(
    #[case] error: PasskeySignUpError,
    #[case] challenged: bool,
) {
    let response = of_passkey_sign_up(error).into_response();

    assert_eq!(
        response.headers().get(WWW_AUTHENTICATE).is_some(),
        challenged
    );
}

#[rstest]
#[case(PasskeySignUpError::Passkey(PasskeyError::Internal))]
#[case(PasskeySignUpError::Failed(PasskeySignUpFailure::Users(UserRepositoryError::Unavailable)))]
#[case(PasskeySignUpError::Failed(PasskeySignUpFailure::Challenges(PasskeyStoreError)))]
#[case(PasskeySignUpError::Failed(PasskeySignUpFailure::Store(
    PasskeySignUpStoreError::Unavailable
)))]
#[case(PasskeySignUpError::Failed(PasskeySignUpFailure::Hashing(HashingFailed { reason: "no".to_owned() })))]
#[case(PasskeySignUpError::Failed(PasskeySignUpFailure::Options("no".to_owned())))]
fn a_failing_dependency_is_the_500_problem_without_detail(#[case] error: PasskeySignUpError) {
    let rejection = of_passkey_sign_up(error);

    assert_eq!(rejection.problem().status, 500);
    assert_eq!(rejection.problem().detail, None);
}
