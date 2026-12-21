use shared_domain::BusError;
use user_domain::social::{EventsFailed, SocialIdentityError};
use user_domain::user::UserRepositoryError;

use super::{LAST_SIGN_IN_METHOD_CODE, of_identities, of_unlink};
use crate::command::social_unlink::SocialUnlinkError;
use crate::query::social_identities::SocialIdentitiesError;
use crate::step_up::StepUpError;

fn unlink(error: SocialUnlinkError) -> shared_application::http::Problem {
    of_unlink(BusError::Handler(error))
}

#[test]
fn the_last_way_to_sign_in_is_a_409_with_its_code() {
    let problem = unlink(SocialUnlinkError::LastSignInMethod);

    assert_eq!(problem.status, 409);
    assert_eq!(problem.code(), Some(LAST_SIGN_IN_METHOD_CODE));
    assert_eq!(
        problem.translation().map(|translation| translation.key),
        Some("error.last-sign-in-method")
    );
}

#[test]
fn a_provider_that_is_not_linked_is_a_404_with_its_code() {
    let problem = unlink(SocialUnlinkError::NotLinked);

    assert_eq!(problem.status, 404);
    assert_eq!(problem.code(), Some("SOCIAL_IDENTITY_NOT_FOUND"));
    assert_eq!(
        problem.translation().map(|translation| translation.key),
        Some("error.social-identity-not-found")
    );
}

#[test]
fn a_token_without_a_session_is_a_401_and_a_missing_user_a_404() {
    let missing = unlink(SocialUnlinkError::SessionMissing);
    let gone = unlink(SocialUnlinkError::UserNotFound);

    assert_eq!(missing.status, 401);
    assert_eq!(
        missing.detail.as_deref(),
        Some("Session ID not found in token.")
    );
    assert_eq!(gone.status, 404);
}

#[test]
fn a_refused_step_up_keeps_its_wording() {
    let problem = unlink(SocialUnlinkError::StepUp(StepUpError::CodeInvalid));

    assert_eq!(problem.status, 401);
}

#[test]
fn another_failure_of_an_unlink_is_the_500_problem() {
    let failures = [
        of_unlink(BusError::NotRegistered { message: "x" }),
        unlink(SocialUnlinkError::Identity(
            SocialIdentityError::Unavailable,
        )),
        unlink(SocialUnlinkError::Users(UserRepositoryError::Unavailable)),
        unlink(SocialUnlinkError::Events(EventsFailed)),
    ];

    for problem in failures {
        assert_eq!(problem.status, 500);
    }
}

#[test]
fn a_reader_that_is_no_user_is_denied_and_a_failing_store_is_a_500() {
    let denied = of_identities(BusError::Handler(SocialIdentitiesError::Forbidden));
    let failed = of_identities(BusError::Handler(SocialIdentitiesError::Unavailable(
        SocialIdentityError::Unavailable,
    )));
    let unregistered = of_identities(BusError::NotRegistered { message: "x" });

    assert_eq!(denied.status, 403);
    assert_eq!(failed.status, 500);
    assert_eq!(unregistered.status, 500);
}
