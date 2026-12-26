use std::time::Duration;

use axum::http::StatusCode;
use axum::http::header::{CONTENT_TYPE, RETRY_AFTER};
use axum::response::Response;
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use user_domain::social::{SocialFlowError, SocialIdentityError};

use super::{of_flow, of_social, seconds};
use crate::command::sign_in::SignInFailure;
use crate::command::social_sign_in::SocialSignInError;
use user_domain::user::UserRepositoryError;

async fn read(response: Response) -> (StatusCode, Option<String>, Value) {
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    let retry = parts
        .headers
        .get(RETRY_AFTER)
        .map(|value| value.to_str().unwrap().to_owned());
    assert!(
        parts
            .headers
            .get(CONTENT_TYPE)
            .is_none_or(|value| value.to_str().unwrap().starts_with("application/"))
    );
    (
        parts.status,
        retry,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn a_flow_that_stopped_has_its_code_detail_and_status() {
    let (status, retry, body) = read(of_flow(SocialFlowError::InvalidState)).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(retry, None);
    assert_eq!(
        body,
        json!({
            "type": "/errors/422",
            "title": "An error occurred",
            "detail": "The authentication request could not be verified.",
            "status": 422,
            "error_code": "invalid_state",
        })
    );
}

#[tokio::test]
async fn the_content_type_is_the_problem_type() {
    let response = of_flow(SocialFlowError::MissingParameters);

    assert_eq!(response.headers()[CONTENT_TYPE], "application/problem+json");
}

#[tokio::test]
async fn an_unavailable_store_asks_the_client_to_wait() {
    let (status, retry, body) = read(of_flow(SocialFlowError::StateStoreUnavailable {
        retry_after: Duration::from_millis(1_200),
    }))
    .await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(retry.as_deref(), Some("2"));
    assert_eq!(body["error_code"], "state_store_unavailable");
}

#[test]
fn the_wait_is_rounded_up_and_never_zero() {
    assert_eq!(seconds(Duration::ZERO), 1);
    assert_eq!(seconds(Duration::from_secs(3)), 3);
    assert_eq!(seconds(Duration::from_millis(3_001)), 4);
}

#[tokio::test]
async fn the_refusals_of_the_link_have_the_php_documents() {
    let cases = [
        (
            SocialSignInError::UnconfirmedAccountLink,
            "unconfirmed_account_link",
            "An unconfirmed account has this email. Confirm it and reset the password.",
        ),
        (
            SocialSignInError::DuplicateEmail,
            "duplicate_email",
            "Email address matches multiple local users; automatic linking is blocked.",
        ),
        (
            SocialSignInError::SocialIdentityUnlinked,
            "social_identity_unlinked",
            "This provider account was unlinked. Sign in another way to link it again.",
        ),
        (
            SocialSignInError::Identity(SocialIdentityError::ProviderAlreadyLinked),
            "provider_already_linked",
            "This provider is already linked to your account.",
        ),
        (
            SocialSignInError::Identity(SocialIdentityError::ProviderAccountAlreadyLinked),
            "provider_account_already_linked",
            "This provider account is already linked to another user.",
        ),
    ];
    for (error, code, detail) in cases {
        let (status, _, body) = read(of_social(error)).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["error_code"], code);
        assert_eq!(body["detail"], detail);
    }
}

#[rstest::rstest]
#[case(
    SocialSignInError::LinkRefused,
    StatusCode::CONFLICT,
    "duplicate_email"
)]
#[case(
    SocialSignInError::AccountChanged,
    StatusCode::BAD_REQUEST,
    "account_changed"
)]
#[tokio::test]
async fn a_change_of_the_account_that_overtakes_the_sign_in_is_a_refusal(
    #[case] error: SocialSignInError,
    #[case] expected: StatusCode,
    #[case] code: &str,
) {
    let (status, _, body) = read(of_social(error)).await;

    assert_eq!((status, &body["error_code"]), (expected, &code.into()));
}

#[tokio::test]
async fn a_flow_error_keeps_its_own_document() {
    let (status, _, body) = read(of_social(SocialSignInError::Flow(
        SocialFlowError::ProviderUnavailable,
    )))
    .await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error_code"], "provider_unavailable");
}

#[tokio::test]
async fn a_missing_user_is_a_404() {
    let (status, _, _) = read(of_social(SocialSignInError::UserNotFound)).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_failure_of_a_store_is_a_500_without_its_cause() {
    let failures = [
        SocialSignInError::Identity(SocialIdentityError::Unavailable),
        SocialSignInError::Identity(SocialIdentityError::NotFound),
        SocialSignInError::Users(UserRepositoryError::Unavailable),
        SocialSignInError::Hashing(user_domain::credential::HashingFailed {
            reason: "secret reason".to_owned(),
        }),
        SocialSignInError::Session(SignInFailure::Sessions(
            user_domain::session::SessionStoreError,
        )),
    ];
    for error in failures {
        let (status, _, body) = read(of_social(error)).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!body.to_string().contains("secret"));
    }
}

#[tokio::test]
async fn a_locked_account_answers_423_with_the_wait_of_the_lock() {
    let (status, retry, body) = read(of_social(SocialSignInError::Locked {
        retry_after: Duration::from_mins(15),
    }))
    .await;

    assert_eq!(status, StatusCode::LOCKED);
    assert_eq!(retry.as_deref(), Some("900"));
    assert_eq!(body["error_code"], "account_locked");
    assert_eq!(body["detail"], "Account temporarily locked");
}

#[tokio::test]
async fn an_unavailable_lockout_store_asks_the_client_to_wait() {
    let (status, retry, body) = read(of_social(SocialSignInError::LockoutUnavailable {
        retry_after: Duration::from_secs(5),
    }))
    .await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(retry.as_deref(), Some("5"));
    assert_eq!(body["error_code"], "temporarily_unavailable");
}

#[test]
fn a_hash_refused_as_busy_is_503_with_retry_after() {
    let busy = user_domain::credential::HashingFailed::busy();

    let response = of_social(SocialSignInError::Hashing(busy));

    assert_eq!(response.status(), 503);
    assert_eq!(response.headers()["retry-after"], "1");
}
