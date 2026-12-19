use std::sync::Arc;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use tower::ServiceExt as _;
use user_domain::access_token::{Principal, ROLE_USER};

use super::router;
use crate::error::UserReadError;
use crate::http::update_user::doubles::{Buses, OWNER, UpdateState};

async fn put(buses: &Arc<Buses>, body: &str) -> (StatusCode, Value) {
    let (router, _document) = router::<UpdateState>().split_for_parts();
    let request = Request::builder()
        .method(Method::PUT)
        .uri(format!("/users/{OWNER}"))
        .header(header::CONTENT_TYPE, "application/json")
        .extension(Principal::new(
            OWNER.to_owned(),
            None,
            vec![ROLE_USER.to_owned()],
        ))
        .body(Body::from(body.to_owned()))
        .unwrap();
    let response = router
        .with_state(UpdateState::over(buses))
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn full() -> String {
    json!({
        "email": "New@Example.com",
        "initials": "New Name",
        "oldPassword": "Password1!",
        "newPassword": "Passw0rd1",
    })
    .to_string()
}

#[tokio::test]
async fn a_replacement_updates_every_field() {
    let buses = Arc::new(Buses::new());

    let (status, body) = put(&buses, &full()).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["initials"], "OW");
    let sent = buses.dispatched();
    assert_eq!(sent[0].email, "New@Example.com");
    assert_eq!(sent[0].new_password.as_deref(), Some("Passw0rd1"));
    assert_eq!(sent[0].old_password.as_deref(), Some("Password1!"));
}

#[tokio::test]
async fn a_missing_required_field_is_a_422() {
    let buses = Arc::new(Buses::new());

    let (status, body) = put(&buses, &json!({"email": "a@example.com"}).to_string()).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let text = body.to_string();
    assert!(text.contains("initials"));
    assert!(text.contains("newPassword"));
    assert_eq!(buses.dispatched().len(), 0);
}

#[tokio::test]
async fn a_body_that_is_not_json_is_a_400() {
    let buses = Arc::new(Buses::new());

    let (status, _body) = put(&buses, "[1").await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_missing_user_is_a_404_before_the_body_is_read() {
    let mut buses = Buses::new();
    buses.read = Err(UserReadError::NotFound);

    let (status, _body) = put(&Arc::new(buses), "").await;

    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[rstest::rstest]
#[case::plain_text(Some("text/plain"))]
#[case::xml(Some("application/xml"))]
#[case::form(Some("application/x-www-form-urlencoded"))]
#[case::none(None)]
#[tokio::test]
async fn a_body_that_is_not_json_by_media_type_is_a_415(#[case] content_type: Option<&str>) {
    let buses = Arc::new(Buses::new());
    let (router, _document) = router::<UpdateState>().split_for_parts();
    let mut request = Request::builder()
        .method(Method::PUT)
        .uri(format!("/users/{OWNER}"))
        .extension(Principal::new(
            OWNER.to_owned(),
            None,
            vec![ROLE_USER.to_owned()],
        ));
    if let Some(content_type) = content_type {
        request = request.header(header::CONTENT_TYPE, content_type);
    }

    let response = router
        .with_state(UpdateState::over(&buses))
        .oneshot(request.body(Body::from(full())).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let problem: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(problem["status"], 415);
    assert_eq!(buses.dispatched().len(), 0);
}

#[rstest::rstest]
#[case("confirmed", json!(true))]
#[case("roles", json!(["ROLE_ADMIN"]))]
#[case("id", json!("0194c0b2-0000-7000-8000-000000000000"))]
#[tokio::test]
async fn an_unknown_member_is_a_400_and_changes_nothing(#[case] name: &str, #[case] value: Value) {
    let buses = Arc::new(Buses::new());
    let mut body: Value = serde_json::from_str(&full()).unwrap();
    body[name] = value;

    let (status, problem) = put(&buses, &body.to_string()).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(problem["status"], 400);
    assert_eq!(problem["detail"], "The request could not be understood.");
    assert_eq!(buses.dispatched().len(), 0);
}
