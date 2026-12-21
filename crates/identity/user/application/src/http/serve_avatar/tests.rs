use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::Value;
use shared_domain::QueryBus;
use shared_domain::port::storage::StorageError;
use test_support::bus::FakeQueryBus;
use tower::ServiceExt as _;

use super::router;
use crate::query::serve_avatar::{AvatarImage, ServeAvatar, ServeAvatarError};

const KEY: &str = "0123456789abcdef0123456789abcdef.webp";

type Outcome = fn() -> Result<AvatarImage, ServeAvatarError>;

fn answering(outcome: Outcome) -> Router {
    let bus: Arc<dyn QueryBus> = Arc::new(FakeQueryBus::answering(move |query: ServeAvatar| {
        assert_eq!(query.key.as_str(), KEY);
        outcome()
    }));
    router::<Arc<dyn QueryBus>>()
        .split_for_parts()
        .0
        .with_state(bus)
}

fn get(key: &str) -> Request<Body> {
    Request::builder()
        .method(Method::GET)
        .uri(format!("/avatars/{key}"))
        .body(Body::empty())
        .unwrap()
}

async fn json_of(response: axum::response::Response) -> Value {
    serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

#[tokio::test]
async fn a_stored_image_is_served_with_the_headers_of_the_php_service() {
    let response = answering(|| Ok(AvatarImage(b"image".to_vec())))
        .oneshot(get(KEY))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers();
    assert_eq!(headers[CONTENT_TYPE], "image/webp");
    assert_eq!(headers[CONTENT_LENGTH], "5");
    assert_eq!(
        headers[CONTENT_DISPOSITION],
        "inline; filename=\"avatar.webp\""
    );
    assert_eq!(headers[X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(headers[CACHE_CONTROL], "public, max-age=86400, immutable");
    assert_eq!(
        response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .as_ref(),
        b"image"
    );
}

#[tokio::test]
async fn a_missing_object_is_the_404_document_with_the_avatar_detail() {
    let response = answering(|| Err(ServeAvatarError::NotFound))
        .oneshot(get(KEY))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = json_of(response).await;
    assert_eq!(body["detail"], "Avatar not found.");
    assert_eq!(body["type"], "/errors/404");
}

#[tokio::test]
async fn an_unavailable_store_is_the_503_document() {
    let response = answering(|| Err(ServeAvatarError::Unavailable(StorageError::new("down"))))
        .oneshot(get(KEY))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = json_of(response).await;
    assert_eq!(body["detail"], "Avatar storage is temporarily unavailable.");
}

#[tokio::test]
async fn a_key_that_has_not_the_key_form_is_a_404_before_the_store_is_asked() {
    for key in [
        "..%2F..%2Fetc%2Fpasswd",
        "ABCDEF0123456789abcdef0123456789.webp",
        "a.webp",
    ] {
        let response = answering(|| panic!("the store must not be asked"))
            .oneshot(get(key))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{key}");
    }
}

#[test]
fn the_nul_answer_is_documented_as_a_422_problem() {
    let (_router, document) = router::<Arc<dyn QueryBus>>().split_for_parts();
    let document = serde_json::to_value(document).unwrap();
    let responses = &document["paths"]["/avatars/{key}"]["get"]["responses"];

    assert!(
        responses["422"]["content"]
            .as_object()
            .unwrap()
            .contains_key("application/problem+json")
    );
}
