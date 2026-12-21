use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::header::CONTENT_TYPE;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::Value;
use shared_domain::{BusError, CommandBus, QueryBus};
use test_support::bus::{FakeCommandBus, FakeQueryBus};
use test_support::users::record;
use tower::ServiceExt as _;
use user_domain::user::UserRepositoryError;

use super::{check, confirm, of_confirm, router};
use crate::command::confirm_user::{
    ConfirmUser, ConfirmUserError, ConfirmationFound, ConfirmationTarget,
};
use crate::query::get_user::UserView;

#[derive(Clone)]
struct State {
    queries: Arc<dyn QueryBus>,
    commands: Arc<dyn CommandBus>,
}

impl axum::extract::FromRef<State> for Arc<dyn QueryBus> {
    fn from_ref(state: &State) -> Self {
        Arc::clone(&state.queries)
    }
}

impl axum::extract::FromRef<State> for Arc<dyn CommandBus> {
    fn from_ref(state: &State) -> Self {
        Arc::clone(&state.commands)
    }
}

fn view() -> UserView {
    UserView {
        id: "8be90127-9840-4235-a6da-39b8debfb223".to_owned(),
        email: "a@example.com".to_owned(),
        initials: "AB".to_owned(),
        confirmed: false,
        has_password: true,
        pending_email: None,
        two_factor_enabled: None,
        avatar_url: None,
    }
}

fn found() -> ConfirmationFound {
    ConfirmationFound {
        view: view(),
        token_hash: "digest-abc".to_owned(),
        user: record("8be90127-9840-4235-a6da-39b8debfb223", "a@example.com"),
    }
}

fn buses(
    target: Result<ConfirmationFound, ConfirmUserError>,
    command: Result<(), ConfirmUserError>,
) -> (Arc<dyn QueryBus>, Arc<dyn CommandBus>) {
    let queries: Arc<dyn QueryBus> = Arc::new(FakeQueryBus::answering(
        move |_query: ConfirmationTarget| target.clone(),
    ));
    let commands: Arc<dyn CommandBus> =
        Arc::new(FakeCommandBus::handling(move |_command: ConfirmUser| {
            command.clone()
        }));
    (queries, commands)
}

fn app(queries: Arc<dyn QueryBus>, commands: Arc<dyn CommandBus>) -> Router {
    router::<State>()
        .split_for_parts()
        .0
        .with_state(State { queries, commands })
}

async fn patch(app: Router, body: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(Method::PATCH)
        .uri("/users/confirm")
        .header(CONTENT_TYPE, "application/merge-patch+json")
        .body(Body::from(body.to_owned()))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn a_valid_token_answers_200_without_a_body() {
    let (queries, commands) = buses(Ok(found()), Ok(()));
    let (status, body) = patch(app(queries, commands), r#"{"token":"abc"}"#).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, Value::Null);
}

#[tokio::test]
async fn a_missing_or_blank_token_answers_422_with_the_not_blank_message() {
    for body in ["{}", r#"{"token":""}"#, "[]"] {
        let (queries, commands) = buses(Ok(found()), Ok(()));
        let (status, problem) = patch(app(queries, commands), body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(problem["violations"][0]["propertyPath"], "token");
        assert_eq!(problem["violations"][0]["message"], "not.blank");
    }
}

#[tokio::test]
async fn an_unknown_token_answers_404() {
    let (queries, commands) = buses(Err(ConfirmUserError::TokenNotFound), Ok(()));
    let (status, problem) = patch(app(queries, commands), r#"{"token":"abc"}"#).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(problem["detail"], "error.token-not-found");
}

#[tokio::test]
async fn a_token_used_in_between_answers_404() {
    let (queries, commands) = buses(Ok(found()), Err(ConfirmUserError::TokenNotFound));
    let (status, _problem) = patch(app(queries, commands), r#"{"token":"abc"}"#).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_failing_store_answers_500() {
    let (queries, commands) = buses(
        Err(ConfirmUserError::Store(UserRepositoryError::Unavailable)),
        Ok(()),
    );
    let (status, _problem) = patch(app(queries, commands), r#"{"token":"abc"}"#).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn the_confirmed_view_is_returned_to_the_graphql_adapter() {
    let (queries, commands) = buses(Ok(found()), Ok(()));
    let confirmed = confirm(&queries, &commands, "abc").await.unwrap();
    assert!(confirmed.confirmed);
    assert_eq!(confirmed.email, "a@example.com");
}

#[test]
fn the_problems_carry_the_php_codes() {
    assert!(check("x").is_ok());
    assert_eq!(check("").unwrap_err().status, 422);
    let missing = of_confirm(BusError::Handler(ConfirmUserError::UserNotFound));
    assert_eq!(missing.status, 404);
    assert_eq!(missing.code(), Some("USER_NOT_FOUND"));
    let token = of_confirm(BusError::Handler(ConfirmUserError::TokenNotFound));
    assert_eq!(token.code(), Some("CONFIRMATION_TOKEN_NOT_FOUND"));
    let internal = of_confirm(BusError::NotRegistered { message: "x" });
    assert_eq!(internal.status, 500);
}
