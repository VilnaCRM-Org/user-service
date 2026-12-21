use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::middleware::from_fn;
use axum::routing::get;
use http_body_util::BodyExt as _;
use rstest::rstest;
use serde_json::Value;
use tower::ServiceExt as _;

use super::validate_query;

async fn show() -> &'static str {
    "shown"
}

async fn answer(uri: &str) -> (StatusCode, Value) {
    let router = Router::new()
        .route("/api/users", get(show))
        .route("/api/other", get(show))
        .layer(from_fn(validate_query));
    let response = router
        .oneshot(Request::get(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[rstest]
#[case("/api/users")]
#[case("/api/users?page=1")]
#[case("/api/users?page=3&itemsPerPage=100&partial=true")]
#[case("/api/users?page=9223372036854775807")]
#[case("/api/users?page=9223372036854775808&itemsPerPage=30")]
#[case("/api/users?page=99999999999999999999999999")]
#[case("/api/users?page=0007")]
#[case("/api/users?partial=FALSE")]
#[case("/api/users?partial=%20true%20")]
#[case("/api/other?anything=1&page=abc")]
#[tokio::test]
async fn a_valid_query_reaches_the_handler(#[case] uri: &str) {
    assert_eq!(answer(uri).await.0, StatusCode::OK);
}

#[rstest]
#[case("/api/users?page=0")]
#[case("/api/users?page=0000000000000000000000")]
#[case("/api/users?page=%2B1")]
#[case("/api/users?itemsPerPage=9223372036854775808")]
#[case("/api/users?page=-1")]
#[case("/api/users?page=abc")]
#[case("/api/users?page=")]
#[case("/api/users?page[]=1")]
#[case("/api/users?itemsPerPage=0")]
#[case("/api/users?itemsPerPage=101")]
#[case("/api/users?itemsPerPage=x")]
#[tokio::test]
async fn a_bad_pagination_value_is_a_400_problem(#[case] uri: &str) {
    let (status, body) = answer(uri).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["type"], "/errors/400");
    assert_eq!(body["title"], "Invalid pagination value");
    assert_eq!(
        body["detail"],
        "Page and itemsPerPage must be greater than or equal to 1."
    );
}

#[rstest]
#[case("/api/users?partial=yes")]
#[case("/api/users?partial=1")]
#[case("/api/users?partial=")]
#[case("/api/users?partial[]=true")]
#[tokio::test]
async fn a_bad_partial_value_is_a_400_problem(#[case] uri: &str) {
    let (status, body) = answer(uri).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["title"], "Invalid partial pagination value");
    assert_eq!(
        body["detail"],
        "The partial parameter must be either true or false."
    );
}

#[tokio::test]
async fn unknown_parameters_are_listed_in_the_order_given_once() {
    let (status, body) = answer("/api/users?b=1&page=1&a=2&b=3&c[x]=4").await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["title"], "Invalid query parameter");
    assert_eq!(body["detail"], "Unknown query parameter(s): b, a, c");
}

#[tokio::test]
async fn an_unknown_parameter_is_reported_before_a_bad_value() {
    let (_status, body) = answer("/api/users?page=0&x=1").await;

    assert_eq!(body["title"], "Invalid query parameter");
}

#[tokio::test]
async fn the_first_bad_value_in_the_order_page_items_partial_wins() {
    let (_status, body) = answer("/api/users?partial=x&itemsPerPage=0").await;

    assert_eq!(body["title"], "Invalid pagination value");
}

#[tokio::test]
async fn a_query_string_that_cannot_be_decoded_is_treated_as_empty() {
    assert_eq!(
        answer("/api/users?%ff=%ff").await.0,
        StatusCode::BAD_REQUEST
    );
}
