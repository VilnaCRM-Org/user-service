use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::header::{ACCEPT, CONTENT_TYPE, WWW_AUTHENTICATE};
use axum::http::{Method, Request, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use shared_domain::QueryBus;
use test_support::bus::FakeQueryBus;
use tower::ServiceExt as _;
use user_domain::access_token::{Principal, ROLE_USER};

use crate::error::UserReadError;
use crate::http::router;
use crate::query::get_user::{GetUser, UserView};

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";

fn view(id: &str) -> UserView {
    UserView {
        id: id.to_owned(),
        email: "a@example.com".to_owned(),
        initials: "AB".to_owned(),
        confirmed: true,
        has_password: true,
        pending_email: None,
        two_factor_enabled: Some(false),
        avatar_url: None,
    }
}

fn app(bus: FakeQueryBus) -> Router {
    let bus: Arc<dyn QueryBus> = Arc::new(bus);
    router::<Arc<dyn QueryBus>>()
        .split_for_parts()
        .0
        .with_state(bus)
}

fn answering(outcome: Result<UserView, UserReadError>) -> Router {
    app(FakeQueryBus::answering(move |_query: GetUser| {
        outcome.clone()
    }))
}

fn principal() -> Principal {
    Principal::new(OWNER.to_owned(), None, vec![ROLE_USER.to_owned()])
}

fn get(path: &str, signed_in: bool, accept: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder().method(Method::GET).uri(path);
    if signed_in {
        builder = builder.extension(principal());
    }
    if let Some(accept) = accept {
        builder = builder.header(ACCEPT, accept);
    }
    builder.body(Body::empty()).unwrap()
}

async fn json_of(response: Response) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn the_owner_reads_the_record_as_json() {
    let response = answering(Ok(view(OWNER)))
        .oneshot(get(&format!("/users/{OWNER}"), true, None))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[CONTENT_TYPE],
        "application/json; charset=utf-8"
    );
    let body = json_of(response).await;
    assert_eq!(body["id"], OWNER);
    assert_eq!(body["twoFactorEnabled"], false);
    assert_eq!(body["avatarUrl"], Value::Null);
}

#[tokio::test]
async fn the_record_is_json_ld_when_the_client_asks_for_it() {
    let response = answering(Ok(view(OWNER)))
        .oneshot(get(
            &format!("/users/{OWNER}"),
            true,
            Some("application/ld+json"),
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        json_of(response).await["@id"],
        json!(format!("/api/users/{OWNER}"))
    );
}

#[tokio::test]
async fn the_query_carries_the_id_and_the_principal() {
    let bus: Arc<dyn QueryBus> = Arc::new(FakeQueryBus::answering(|query: GetUser| {
        assert_eq!(query.id, "from-the-path");
        assert_eq!(query.caller, Some(principal()));
        Ok(view(OWNER))
    }));
    let app = router::<Arc<dyn QueryBus>>()
        .split_for_parts()
        .0
        .with_state(bus);

    let response = app
        .oneshot(get("/users/from-the-path", true, None))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_request_without_a_principal_is_401() {
    let response = answering(Ok(view(OWNER)))
        .oneshot(get(&format!("/users/{OWNER}"), false, None))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
}

#[tokio::test]
async fn another_users_record_is_403() {
    let response = answering(Err(UserReadError::Forbidden))
        .oneshot(get(&format!("/users/{OWNER}"), true, None))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(json_of(response).await["detail"], "Access Denied.");
}

#[tokio::test]
async fn a_missing_user_is_404() {
    let response = answering(Err(UserReadError::NotFound))
        .oneshot(get(&format!("/users/{OWNER}"), true, None))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_bus_without_the_handler_is_500() {
    let response = app(FakeQueryBus::unregistered())
        .oneshot(get(&format!("/users/{OWNER}"), true, None))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn an_unsupported_format_is_406_before_the_user_is_read() {
    let bus = FakeQueryBus::answering(|_query: GetUser| Ok(view(OWNER)));
    let asked = Arc::new(bus);
    let state: Arc<dyn QueryBus> = Arc::<FakeQueryBus>::clone(&asked);
    let app = router::<Arc<dyn QueryBus>>()
        .split_for_parts()
        .0
        .with_state(state);

    let response = app
        .oneshot(get(&format!("/users/{OWNER}"), true, Some("text/html")))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_ACCEPTABLE);
    assert_eq!(asked.asked().len(), 0);
}
