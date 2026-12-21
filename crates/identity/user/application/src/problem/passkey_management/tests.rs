use rstest::rstest;
use user_domain::passkey::{PasskeyEventsFailed, PasskeyStoreError};
use user_domain::social::SocialIdentityError;
use user_domain::user::UserRepositoryError;

use super::of_passkey_management;
use crate::command::passkey_management::{PasskeyManagementError, PasskeyManagementFailure};
use crate::step_up::StepUpError;

#[rstest]
#[case(PasskeyManagementError::Forbidden, 403, Some("Access Denied."))]
#[case(
    PasskeyManagementError::Unauthenticated,
    401,
    Some("Authentication required.")
)]
#[case(PasskeyManagementError::NotFound, 404, Some("error.not.found.http"))]
#[case(
    PasskeyManagementError::LastSignInMethod,
    409,
    Some("error.last-sign-in-method")
)]
#[case(
    PasskeyManagementError::StepUp(StepUpError::ReauthenticationRequired),
    403,
    Some("Re-authentication required.")
)]
#[case(
    PasskeyManagementError::StepUp(StepUpError::CodeRequired),
    403,
    Some("Two-factor code required.")
)]
#[case(
    PasskeyManagementError::StepUp(StepUpError::CodeInvalid),
    401,
    Some("Invalid two-factor code.")
)]
fn a_refusal_has_its_status_and_detail(
    #[case] error: PasskeyManagementError,
    #[case] status: u16,
    #[case] detail: Option<&str>,
) {
    let rejection = of_passkey_management(error);

    assert_eq!(rejection.problem().status, status);
    assert_eq!(rejection.into_problem().detail.as_deref(), detail);
}

#[test]
fn the_last_way_to_sign_in_has_the_code_of_the_unlink() {
    let problem = of_passkey_management(PasskeyManagementError::LastSignInMethod).into_problem();

    assert_eq!(problem.code(), Some("LAST_SIGN_IN_METHOD"));
    assert_eq!(
        problem.translation().map(|translation| translation.key),
        Some("error.last-sign-in-method")
    );
}

#[rstest]
#[case(PasskeyManagementFailure::Users(UserRepositoryError::Unavailable))]
#[case(PasskeyManagementFailure::Store(PasskeyStoreError))]
#[case(PasskeyManagementFailure::Identities(SocialIdentityError::Unavailable))]
#[case(PasskeyManagementFailure::Events(PasskeyEventsFailed))]
fn a_failure_is_the_500_problem_without_detail(#[case] failure: PasskeyManagementFailure) {
    let problem = of_passkey_management(PasskeyManagementError::Failed(failure)).into_problem();

    assert_eq!((problem.status, problem.detail), (500, None));
}

#[test]
fn a_locked_second_factor_is_the_423_problem() {
    let error = PasskeyManagementError::StepUp(StepUpError::TooManyAttempts {
        retry_after: std::time::Duration::from_secs(60),
    });

    assert_eq!(of_passkey_management(error).problem().status, 423);
}
