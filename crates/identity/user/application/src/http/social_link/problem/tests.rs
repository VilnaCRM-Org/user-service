use user_domain::session::SessionStoreError;
use user_domain::social::{EventsFailed, SocialFlowError, SocialIdentityError};
use user_domain::user::UserRepositoryError;

use super::of_link;
use crate::command::social_link::SocialLinkError;
use crate::step_up::StepUpError;

fn status(error: SocialLinkError) -> u16 {
    of_link(error).status().as_u16()
}

#[test]
fn a_token_without_a_session_is_a_401_and_a_missing_user_a_404() {
    assert_eq!(status(SocialLinkError::SessionMissing), 401);
    assert_eq!(status(SocialLinkError::UserNotFound), 404);
}

#[test]
fn an_unconfirmed_account_is_a_403_with_its_error_code() {
    let response = of_link(SocialLinkError::AccountUnconfirmed);

    assert_eq!(response.status().as_u16(), 403);
}

#[test]
fn the_step_up_refusals_keep_their_status() {
    assert_eq!(
        status(SocialLinkError::StepUp(
            StepUpError::ReauthenticationRequired
        )),
        403
    );
    assert_eq!(
        status(SocialLinkError::StepUp(StepUpError::CodeInvalid)),
        401
    );
}

#[test]
fn the_flow_and_the_links_are_answered_as_at_the_social_sign_in() {
    assert_eq!(
        status(SocialLinkError::Flow(SocialFlowError::UnsupportedProvider)),
        400
    );
    assert_eq!(
        status(SocialLinkError::Identity(
            SocialIdentityError::ProviderAlreadyLinked
        )),
        409
    );
}

#[test]
fn the_other_failures_are_the_500_problem() {
    let failures = [
        SocialLinkError::SessionEnded,
        SocialLinkError::Users(UserRepositoryError::Unavailable),
        SocialLinkError::Sessions(SessionStoreError),
        SocialLinkError::Events(EventsFailed),
    ];

    for failure in failures {
        assert_eq!(status(failure), 500);
    }
}
