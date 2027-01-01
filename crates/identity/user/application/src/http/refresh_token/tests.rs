use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::header::{CONTENT_TYPE, SET_COOKIE, WWW_AUTHENTICATE};
use axum::http::{Method, Request, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use shared_application::http::ClientAddress;
use tower::ServiceExt as _;

use super::RefreshTokenState;
use crate::command::refresh_token::doubles::{Failing, MemoryStore, Parts, Rig, SESSION_ID};
use crate::command::sign_in::doubles::USER_ID;
use crate::command::sign_in::session::IssuedTokens;
use crate::http::refresh_token_router;

struct App {
    router: Router,
    rig: Rig,
}

fn app(parts: Parts) -> App {
    let rig = parts.rig();
    let state = RefreshTokenState {
        handler: Arc::new(rig.handler.clone()),
    };
    App {
        router: refresh_token_router::<RefreshTokenState>()
            .split_for_parts()
            .0
            .with_state(state),
        rig,
    }
}

fn post(body: &str) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri("/token")
        .header(CONTENT_TYPE, "application/json")
        .extension(ClientAddress(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 4))))
        .body(Body::from(body.to_owned()))
        .unwrap()
}

async fn send(app: &App, body: &str) -> (Response, Value) {
    let response = app.router.clone().oneshot(post(body)).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (Response::from_parts(parts, Body::empty()), json)
}

fn token(secret: &str) -> String {
    json!({"refreshToken": secret}).to_string()
}

#[tokio::test]
async fn a_valid_token_answers_200_with_the_new_pair_and_no_cookie() {
    let app = app(Parts::default());

    let (response, body) = send(&app, &token("secret-0")).await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[CONTENT_TYPE], "application/json");
    assert!(response.headers().get(SET_COOKIE).is_none());
    assert_eq!(
        body,
        json!({
            "access_token": format!("jwt:{USER_ID}:{SESSION_ID}"),
            "refresh_token": "secret-1",
        })
    );
    assert!(app.rig.store.token("digest:secret-0").is_rotated());
}

#[tokio::test]
async fn an_invalid_token_answers_401_with_the_bearer_challenge() {
    let app = app(Parts::default());

    let (response, body) = send(&app, &token("invalid-token-string")).await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
    assert_eq!(response.headers()[CONTENT_TYPE], "application/problem+json");
    assert_eq!(body["detail"], "Invalid refresh token.");
}

#[tokio::test]
async fn a_replayed_token_answers_401_and_revokes_the_session() {
    let app = app(Parts::default());
    send(&app, &token("secret-0")).await;
    app.rig.clock.advance(std::time::Duration::from_secs(61));

    let (response, _body) = send(&app, &token("secret-0")).await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(app.rig.store.session(SESSION_ID).is_revoked());
}

#[tokio::test]
async fn the_audit_names_the_address_of_the_request_and_not_the_one_of_the_session() {
    let app = app(Parts::default());

    send(&app, &token("secret-0")).await;

    let events = app.rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].client_ip, Some("198.51.100.4".parse().unwrap()));
}

#[tokio::test]
async fn a_failing_store_answers_500_without_the_cause() {
    let app = app(Parts {
        store: MemoryStore {
            failing: Some(Failing::FindToken),
            ..MemoryStore::default()
        },
        ..Parts::default()
    });

    let (response, body) = send(&app, &token("secret-0")).await;

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(body["detail"], "Internal Server Error");
}

#[tokio::test]
async fn a_blank_or_missing_token_answers_422_with_the_violation() {
    let app = app(Parts::default());

    for body in ["{}", &token("")] {
        let (response, body) = send(&app, body).await;

        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let violations = body["violations"].as_array().unwrap();
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0]["propertyPath"], "refreshToken");
    }
    assert!(!app.rig.store.token("digest:secret-0").is_rotated());
}

#[tokio::test]
async fn a_body_that_is_not_json_answers_400() {
    let app = app(Parts::default());

    let (response, _body) = send(&app, "{not json").await;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[test]
fn the_operation_is_documented_as_the_contract_has_it() {
    let (_router, document) = refresh_token_router::<RefreshTokenState>().split_for_parts();
    let document = serde_json::to_value(document).unwrap();
    let operation = &document["paths"]["/token"]["post"];

    assert_eq!(operation["operationId"], "refresh_token_http");
    assert_eq!(operation["tags"], json!(["Authentication"]));
    assert_eq!(operation["summary"], "Refresh access token");
    let content = operation["requestBody"]["content"].as_object().unwrap();
    let mut types: Vec<&str> = content.keys().map(String::as_str).collect();
    types.sort_unstable();
    assert_eq!(
        types,
        [
            "application/graphql",
            "application/json",
            "application/ld+json"
        ]
    );
    let mut statuses: Vec<&str> = operation["responses"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    statuses.sort_unstable();
    assert_eq!(statuses, ["200", "400", "401", "415", "422", "500"]);
}

#[test]
fn the_output_holds_the_two_tokens() {
    let output = super::RefreshTokenOutput::of(IssuedTokens {
        access_token: "a".to_owned(),
        refresh_token: "r".to_owned(),
    });

    assert_eq!(
        serde_json::to_value(output).unwrap(),
        json!({"access_token": "a", "refresh_token": "r"})
    );
}
