use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::header::{ACCEPT, CONTENT_TYPE};
use axum::http::{Method, Request, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt as _;
use rstest::rstest;
use serde_json::{Value, json};
use shared_domain::QueryBus;
use test_support::bus::FakeQueryBus;
use tower::ServiceExt as _;
use user_domain::access_token::{Principal, ROLE_USER};

use crate::error::UserReadError;
use crate::http::router;
use crate::query::get_user::UserView;
use crate::query::list_users::ListUsers;

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";

fn view() -> UserView {
    UserView {
        id: OWNER.to_owned(),
        email: "a@example.com".to_owned(),
        initials: "AB".to_owned(),
        confirmed: false,
        has_password: true,
        pending_email: Some("b@example.com".to_owned()),
        two_factor_enabled: Some(true),
        avatar_url: Some("https://cdn.example.com/k.webp".to_owned()),
    }
}

fn app(bus: FakeQueryBus) -> Router {
    let bus: Arc<dyn QueryBus> = Arc::new(bus);
    router::<Arc<dyn QueryBus>>()
        .split_for_parts()
        .0
        .with_state(bus)
}

fn answering(outcome: Result<Vec<UserView>, UserReadError>) -> Router {
    app(FakeQueryBus::answering(move |_query: ListUsers| {
        outcome.clone()
    }))
}

fn get(path: &str, signed_in: bool, accept: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder().method(Method::GET).uri(path);
    if signed_in {
        builder = builder.extension(Principal::new(
            OWNER.to_owned(),
            None,
            vec![ROLE_USER.to_owned()],
        ));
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
async fn the_json_collection_is_an_array_of_the_own_record() {
    let response = answering(Ok(vec![view()]))
        .oneshot(get("/users?page=1&itemsPerPage=10", true, None))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[CONTENT_TYPE],
        "application/json; charset=utf-8"
    );
    let body = json_of(response).await;
    assert_eq!(body.as_array().map(Vec::len), Some(1));
    assert_eq!(body[0]["id"], OWNER);
    assert_eq!(body[0]["twoFactorEnabled"], true);
    assert_eq!(body[0]["pendingEmail"], "b@example.com");
}

#[tokio::test]
async fn the_defaults_are_page_one_of_thirty() {
    let response = answering(Ok(vec![view()]))
        .oneshot(get("/users", true, Some("application/ld+json")))
        .await
        .unwrap();

    let body = json_of(response).await;
    assert_eq!(body["@type"], "Collection");
    assert_eq!(body["totalItems"], 1);
    assert_eq!(body["view"]["@id"], "/users?page=1");
    assert_eq!(body["member"][0]["@id"], format!("/api/users/{OWNER}"));
}

#[tokio::test]
async fn a_page_beyond_the_records_is_empty() {
    let response = answering(Ok(vec![view()]))
        .oneshot(get("/users?page=2&itemsPerPage=1", true, None))
        .await
        .unwrap();

    assert_eq!(json_of(response).await, json!([]));
}

#[rstest]
#[case::int_max("9223372036854775807")]
#[case::past_int_max("9223372036854775808")]
#[case::between_int_max_and_uint_max("18446744073709551615")]
#[case::past_uint_max("18446744073709551616")]
#[case::far_past("99999999999999999999999999")]
#[tokio::test]
async fn a_page_number_that_overflows_saturates_at_the_largest_integer(#[case] page: &str) {
    let json = answering(Ok(vec![view()]))
        .oneshot(get(
            &format!("/users?page={page}&itemsPerPage=30"),
            true,
            None,
        ))
        .await
        .unwrap();
    assert_eq!(json.status(), StatusCode::OK);
    assert_eq!(json_of(json).await, json!([]));

    let linked = answering(Ok(vec![view()]))
        .oneshot(get(
            &format!("/users?page={page}&itemsPerPage=30"),
            true,
            Some("application/ld+json"),
        ))
        .await
        .unwrap();
    assert_eq!(linked.status(), StatusCode::OK);
    assert_eq!(
        json_of(linked).await["view"]["@id"],
        "/users?page=9223372036854775807&itemsPerPage=30"
    );
}

#[tokio::test]
async fn a_page_number_that_is_not_digits_is_refused_without_the_pipeline() {
    let response = answering(Ok(vec![view()]))
        .oneshot(get("/users?page=abc", true, None))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn the_partial_flag_is_accepted_in_any_case() {
    let response = answering(Ok(vec![view()]))
        .oneshot(get("/users?partial=TRUE", true, None))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn the_bounds_of_the_contract_are_checked_even_without_the_pipeline() {
    for query in ["page=0", "itemsPerPage=0", "itemsPerPage=101"] {
        let response = answering(Ok(vec![view()]))
            .oneshot(get(&format!("/users?{query}"), true, None))
            .await
            .unwrap();

        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{query}"
        );
    }
}

#[tokio::test]
async fn a_request_without_a_principal_is_401() {
    let response = answering(Ok(vec![view()]))
        .oneshot(get("/users", false, None))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_forbidden_caller_is_403() {
    let response = answering(Err(UserReadError::Forbidden))
        .oneshot(get("/users", true, None))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_unsupported_format_is_406() {
    let response = answering(Ok(vec![view()]))
        .oneshot(get("/users", true, Some("text/csv")))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_ACCEPTABLE);
}
