use axum::http::header::WWW_AUTHENTICATE;
use axum::response::IntoResponse as _;
use user_domain::session::SessionStoreError;

use super::{INVALID_REFRESH_TOKEN, of_refresh};
use crate::command::refresh_token::RefreshError;

#[test]
fn an_invalid_token_is_a_401_with_a_bearer_challenge() {
    let rejection = of_refresh(RefreshError::Invalid);

    assert_eq!(rejection.problem().status, 401);
    assert_eq!(
        rejection.problem().detail.as_deref(),
        Some(INVALID_REFRESH_TOKEN)
    );
    assert_eq!(rejection.retry_after(), None);
    assert_eq!(
        rejection.into_response().headers()[WWW_AUTHENTICATE],
        "Bearer"
    );
}

#[test]
fn a_failure_is_the_500_problem_without_the_cause() {
    let rejection = of_refresh(RefreshError::from(SessionStoreError));

    assert_eq!(rejection.problem().status, 500);
    assert_eq!(rejection.problem().detail, None);
    assert!(
        rejection
            .into_response()
            .headers()
            .get(WWW_AUTHENTICATE)
            .is_none()
    );
}
