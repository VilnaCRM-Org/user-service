use std::sync::Arc;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use tower::ServiceExt as _;
use user_domain::access_token::{Principal, ROLE_USER};

use super::doubles::{Buses, OWNER, UpdateState};
use super::router;
use crate::command::update_user::UpdateUserError;
use crate::error::UserReadError;
use crate::testing::{LANGUAGES, send_in};

fn principal() -> Principal {
    Principal::new(
        OWNER.to_owned(),
        Some("sid".to_owned()),
        vec![ROLE_USER.to_owned()],
    )
}

async fn patch(
    buses: &Arc<Buses>,
    signed_in: bool,
    accept: Option<&str>,
    body: &str,
) -> (StatusCode, Value, axum::http::HeaderMap) {
    let (router, _document) = router::<UpdateState>().split_for_parts();
    let mut request = Request::builder()
        .method(Method::PATCH)
        .uri(format!("/users/{OWNER}"))
        .header(header::CONTENT_TYPE, "application/merge-patch+json");
    if let Some(accept) = accept {
        request = request.header(header::ACCEPT, accept);
    }
    if signed_in {
        request = request.extension(principal());
    }
    let response = router
        .with_state(UpdateState::over(buses))
        .oneshot(request.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        headers,
    )
}

#[tokio::test]
async fn a_patch_updates_and_answers_the_account() {
    let buses = Arc::new(Buses::new());

    let (status, body, _headers) = patch(
        &buses,
        true,
        None,
        &json!({"initials": " New Name "}).to_string(),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["email"], "owner@example.com");
    let sent = buses.dispatched();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].id, OWNER);
    assert_eq!(sent[0].email, "owner@example.com");
    assert_eq!(
        sent[0]
            .initials
            .as_ref()
            .map(user_domain::user::Initials::as_str),
        Some("New Name")
    );
    assert_eq!(sent[0].new_password, None);
    assert_eq!(sent[0].caller, principal());
}

#[tokio::test]
async fn an_address_is_lowercased_and_checked_against_the_others() {
    let buses = Arc::new(Buses::new());

    let (status, _body, _headers) = patch(
        &buses,
        true,
        None,
        &json!({"email": "New@Example.COM"}).to_string(),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(buses.dispatched()[0].email, "new@example.com");
    assert!(buses.asked().contains(&"EmailTakenByOther"));
}

#[tokio::test]
async fn an_empty_patch_is_dispatched_with_the_current_values() {
    let buses = Arc::new(Buses::new());

    let (status, _body, _headers) = patch(&buses, true, None, "{}").await;

    assert_eq!(status, StatusCode::OK);
    let sent = buses.dispatched();
    assert_eq!(sent[0].email, "owner@example.com");
    assert!(sent[0].initials.is_none());
}

#[tokio::test]
async fn a_taken_address_is_a_422() {
    let mut buses = Buses::new();
    buses.taken = Ok(true);
    let buses = Arc::new(buses);

    let (status, body, _headers) = patch(
        &buses,
        true,
        None,
        &json!({"email": "other@example.com"}).to_string(),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.to_string().contains("email"));
    assert_eq!(buses.dispatched().len(), 0);
}

#[tokio::test]
async fn a_null_field_is_a_400_after_the_validation() {
    let buses = Arc::new(Buses::new());

    for (field, message) in [
        ("email", "email must not be null."),
        ("initials", "initials must not be null."),
        ("oldPassword", "oldPassword must not be null."),
        ("newPassword", "newPassword must not be null."),
    ] {
        let (status, body, _headers) =
            patch(&buses, true, None, &json!({ field: null }).to_string()).await;

        assert_eq!(status, StatusCode::BAD_REQUEST, "{field}");
        assert!(body.to_string().contains(message), "{field}: {body}");
    }
    assert_eq!(buses.dispatched().len(), 0);
}

#[tokio::test]
async fn the_first_null_in_the_order_of_the_checks_is_named() {
    let buses = Arc::new(Buses::new());

    let (status, body, _headers) = patch(
        &buses,
        true,
        None,
        r#"{"newPassword": null, "initials": null}"#,
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.to_string().contains("initials must not be null."));
}

#[tokio::test]
async fn a_blank_field_is_a_400() {
    let buses = Arc::new(Buses::new());

    // An empty value of a PATCH is read as blank after the validation (U+0000 is refused earlier,
    // as a 422, like in every other body).
    let (status, body, _headers) =
        patch(&buses, true, None, &json!({"initials": ""}).to_string()).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.to_string().contains("initials must not be blank."));
}

#[tokio::test]
async fn a_body_that_is_not_json_is_a_400() {
    let buses = Arc::new(Buses::new());

    let (status, _body, _headers) = patch(&buses, true, None, "{not json").await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(buses.dispatched().len(), 0);
}

#[tokio::test]
async fn the_record_is_read_before_the_body() {
    let mut buses = Buses::new();
    buses.read = Err(UserReadError::NotFound);
    let buses = Arc::new(buses);

    let (status, _body, _headers) = patch(&buses, true, None, "").await;

    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn another_users_record_is_a_403() {
    let mut buses = Buses::new();
    buses.read = Err(UserReadError::Forbidden);
    let buses = Arc::new(buses);

    let (status, _body, _headers) = patch(&buses, true, None, "{}").await;

    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_unsupported_format_is_a_406() {
    let buses = Arc::new(Buses::new());

    let (status, _body, _headers) = patch(&buses, true, Some("text/csv"), "{}").await;

    assert_eq!(status, StatusCode::NOT_ACCEPTABLE);
}

#[tokio::test]
async fn a_request_without_a_principal_is_a_401() {
    let buses = Arc::new(Buses::new());

    let (status, _body, _headers) = patch(&buses, false, None, "{}").await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_refusal_of_the_command_is_answered_and_the_account_is_not_re_read() {
    let mut buses = Buses::new();
    buses.refusal = || Some(UpdateUserError::InvalidPassword);
    let buses = Arc::new(buses);

    let (status, body, _headers) = patch(
        &buses,
        true,
        None,
        &json!({"oldPassword": "x", "newPassword": "Passw0rd1"}).to_string(),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body.to_string().contains("error.invalid-password"),
        "{body}"
    );
    assert_eq!(
        buses
            .asked()
            .iter()
            .filter(|name| **name == "GetUser")
            .count(),
        1
    );
}

#[tokio::test]
async fn a_failing_lookup_of_the_address_is_a_500() {
    let mut buses = Buses::new();
    buses.taken = Err(UserReadError::Unavailable(
        user_domain::user::UserRepositoryError::Unavailable,
    ));
    let buses = Arc::new(buses);

    let (status, _body, _headers) = patch(
        &buses,
        true,
        None,
        &json!({"email": "a@example.com"}).to_string(),
    )
    .await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(buses.dispatched().len(), 0);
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
        .method(Method::PATCH)
        .uri(format!("/users/{OWNER}"))
        .extension(principal());
    if let Some(content_type) = content_type {
        request = request.header(header::CONTENT_TYPE, content_type);
    }

    let response = router
        .with_state(UpdateState::over(&buses))
        .oneshot(
            request
                .body(Body::from(json!({"initials": "New Name"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let problem: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(problem["status"], 415);
    assert_eq!(buses.dispatched().len(), 0);
}

#[tokio::test]
async fn the_record_is_read_before_the_media_type_is_checked() {
    let mut buses = Buses::new();
    buses.read = Err(UserReadError::NotFound);
    let (router, _document) = router::<UpdateState>().split_for_parts();
    let request = Request::builder()
        .method(Method::PATCH)
        .uri(format!("/users/{OWNER}"))
        .header(header::CONTENT_TYPE, "text/plain")
        .extension(principal())
        .body(Body::from("{}"))
        .unwrap();

    let response = router
        .with_state(UpdateState::over(&Arc::new(buses)))
        .oneshot(request)
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[rstest::rstest]
#[case("confirmed", json!(true))]
#[case("roles", json!(["ROLE_ADMIN"]))]
#[case("id", json!("0194c0b2-0000-7000-8000-000000000000"))]
#[tokio::test]
async fn an_unknown_member_is_a_400_and_changes_nothing(#[case] name: &str, #[case] value: Value) {
    let buses = Arc::new(Buses::new());
    let mut body = json!({"initials": "New Name"});
    body[name] = value;

    let (status, problem, _headers) = patch(&buses, true, None, &body.to_string()).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(problem["status"], 400);
    assert_eq!(problem["detail"], "The request could not be understood.");
    assert_eq!(buses.dispatched().len(), 0);
}

#[tokio::test]
async fn a_string_with_the_nul_character_is_a_422_that_names_the_member() {
    let buses = Arc::new(Buses::new());

    let (status, body, _headers) = patch(
        &buses,
        true,
        None,
        r#"{"initials": "A\u0000B", "newPassword": "Passw0rd\u0000x"}"#,
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let paths: Vec<&str> = body["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|violation| violation["propertyPath"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["initials", "newPassword"]);
    assert_eq!(body["violations"][0]["code"], "TEXT_CONTAINS_NUL");
    assert_eq!(buses.dispatched().len(), 0);
}

#[rstest::rstest]
#[case::empty_array("[]")]
#[case::array_of_objects(r#"[{"initials": "ZZ"}]"#)]
#[case::number("1")]
#[case::string(r#""initials""#)]
#[case::boolean("true")]
#[case::null("null")]
#[tokio::test]
async fn a_body_that_is_no_object_is_a_400_and_changes_nothing(#[case] body: &str) {
    let buses = Arc::new(Buses::new());

    let (status, problem, _headers) = patch(&buses, true, None, body).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(problem["status"], 400);
    assert_eq!(buses.dispatched().len(), 0);
}

#[tokio::test]
async fn a_locked_account_is_a_423_with_retry_after() {
    let mut buses = Buses::new();
    buses.refusal = || {
        Some(UpdateUserError::Locked {
            retry_after: std::time::Duration::from_mins(15),
        })
    };
    let buses = Arc::new(buses);

    let (status, _body, headers) = patch(
        &buses,
        true,
        None,
        &json!({"oldPassword": "x", "newPassword": "Passw0rd1"}).to_string(),
    )
    .await;

    assert_eq!(status, StatusCode::LOCKED);
    assert_eq!(headers[header::RETRY_AFTER], "900");
}

#[tokio::test]
async fn the_command_carries_the_address_of_the_client() {
    let buses = Arc::new(Buses::new());

    patch(
        &buses,
        true,
        None,
        &json!({"initials": "New Name"}).to_string(),
    )
    .await;

    assert_eq!(buses.dispatched()[0].client_address, "");
}

#[tokio::test]
async fn the_update_is_in_the_language_of_the_request() {
    for (tag, locale) in LANGUAGES {
        let buses = Arc::new(Buses::new());
        let (router, _document) = router::<UpdateState>().split_for_parts();
        let request = Request::patch(format!("/users/{OWNER}"))
            .header(header::CONTENT_TYPE, "application/merge-patch+json")
            .extension(principal())
            .body(Body::from(json!({"initials": "New Name"}).to_string()))
            .unwrap();

        let status = send_in(router.with_state(UpdateState::over(&buses)), request, tag).await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(buses.dispatched()[0].locale, locale, "{tag}");
    }
}
