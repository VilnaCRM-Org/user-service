use std::sync::Arc;
use std::time::{Duration, SystemTime};

use axum::Router;
use axum::body::Body;
use axum::http::header::RETRY_AFTER;
use axum::http::{Method, Request, StatusCode};
use axum::response::IntoResponse as _;
use http_body_util::BodyExt as _;
use serde_json::Value;
use shared_domain::{BusError, CommandBus};
use test_support::bus::FakeCommandBus;
use tower::ServiceExt as _;
use user_domain::access_token::{Principal, ROLE_USER};
use user_domain::confirmation::{MailLimitScope, ResendTooSoon, SignupMailLimitReached};
use user_domain::user::UserRepositoryError;

use super::{atom, check_body, of_resend, router};
use crate::command::resend_confirmation::{ResendConfirmation, ResendConfirmationError};
use crate::testing::{LANGUAGES, language_bus, send_in, signed_in};

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb222";

fn app(outcome: Result<(), ResendConfirmationError>) -> Router {
    let bus: Arc<dyn CommandBus> = Arc::new(FakeCommandBus::handling(
        move |_command: ResendConfirmation| outcome.clone(),
    ));
    router::<Arc<dyn CommandBus>>()
        .split_for_parts()
        .0
        .with_state(bus)
}

async fn post(app: Router, signed_in: bool, body: &str) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri(format!("/users/{OWNER}/resend-confirmation-email"));
    if signed_in {
        builder = builder.extension(Principal::new(
            OWNER.to_owned(),
            None,
            vec![ROLE_USER.to_owned()],
        ));
    }
    let response = app
        .oneshot(builder.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn the_owner_gets_200_for_an_empty_body_an_object_and_an_empty_list() {
    for body in ["", "{}", "[]"] {
        let (status, _body) = post(app(Ok(())), true, body).await;
        assert_eq!(status, StatusCode::OK, "{body:?}");
    }
}

#[tokio::test]
async fn an_anonymous_caller_gets_401() {
    let (status, _body) = post(app(Ok(())), false, "").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_body_that_is_not_an_object_gets_400() {
    let (status, invalid) = post(app(Ok(())), true, "{").await;
    let (_status, scalar) = post(app(Ok(())), true, "5").await;
    let (list_status, list) = post(app(Ok(())), true, "[1]").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid["detail"], "Invalid JSON body.");
    assert_eq!(scalar["detail"], "Invalid JSON body.");
    assert_eq!(list_status, StatusCode::BAD_REQUEST);
    assert_eq!(list["detail"], "Request body must be a JSON object.");
    assert!(check_body(b"{}").is_ok());
    assert!(check_body(b"null").is_ok());
}

#[tokio::test]
async fn the_refusals_have_their_statuses() {
    let cases = [
        (ResendConfirmationError::UserNotFound, StatusCode::NOT_FOUND),
        (ResendConfirmationError::Forbidden, StatusCode::FORBIDDEN),
        (
            ResendConfirmationError::TooSoon(ResendTooSoon {
                retry_at: SystemTime::UNIX_EPOCH,
            }),
            StatusCode::TOO_MANY_REQUESTS,
        ),
        (
            ResendConfirmationError::Store(UserRepositoryError::Unavailable),
            StatusCode::INTERNAL_SERVER_ERROR,
        ),
    ];
    for (error, expected) in cases {
        let (status, _body) = post(app(Err(error)), true, "").await;
        assert_eq!(status, expected);
    }
}

#[test]
fn the_wait_is_written_as_an_atom_date_in_utc() {
    let moment = SystemTime::UNIX_EPOCH + Duration::from_secs(1_706_100_181);
    assert_eq!(atom(moment), "2024-01-24T12:43:01+00:00");
}

#[test]
fn the_too_soon_problem_carries_the_moment_and_the_code() {
    let problem = of_resend(BusError::Handler(ResendConfirmationError::TooSoon(
        ResendTooSoon {
            retry_at: SystemTime::UNIX_EPOCH,
        },
    )));
    assert_eq!(problem.status, 429);
    assert_eq!(problem.code(), Some("CONFIRMATION_RESEND_TOO_SOON"));
    assert_eq!(problem.translation().unwrap().args.len(), 1);
    assert_eq!(
        of_resend(BusError::NotRegistered { message: "x" }).status,
        500
    );
}

#[tokio::test]
async fn a_used_up_mail_limit_is_a_429_with_its_code_and_retry_after() {
    for (scope, code) in [
        (MailLimitScope::Everyone, "SIGNUP_DAILY_LIMIT_REACHED"),
        (MailLimitScope::Recipient, "SIGNUP_RECIPIENT_LIMIT_REACHED"),
    ] {
        let refusal = ResendConfirmationError::MailLimit(SignupMailLimitReached {
            scope,
            retry_after: Duration::from_secs(90),
        });

        let (status, body) = post(app(Err(refusal.clone())), true, "").await;
        let response = of_resend(BusError::Handler(refusal)).into_response();

        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(body["code"], code);
        assert_eq!(response.headers()[RETRY_AFTER], "90");
    }
}

#[tokio::test]
async fn the_mail_is_asked_for_in_the_language_of_the_request() {
    for (tag, locale) in LANGUAGES {
        let (bus, languages) = language_bus(|command: &ResendConfirmation| command.locale);
        let bus: Arc<dyn CommandBus> = bus;
        let router = router::<Arc<dyn CommandBus>>()
            .split_for_parts()
            .0
            .with_state(bus);
        let request = Request::post(format!("/users/{OWNER}/resend-confirmation-email"))
            .extension(signed_in(OWNER))
            .body(Body::empty())
            .unwrap();

        let status = send_in(router, request, tag).await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(languages.taken(), [locale], "{tag}");
    }
}
