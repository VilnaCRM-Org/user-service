use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::header::{CONTENT_TYPE, RETRY_AFTER, SET_COOKIE, WWW_AUTHENTICATE};
use axum::http::{Method, Request, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use shared_application::http::ClientAddress;
use test_support::clock::FakeClock;
use test_support::users::InMemoryUsers;
use tower::ServiceExt as _;

use super::SignInState;
use super::cookie::AuthCookie;
use crate::command::sign_in::doubles::{
    CountingLockout, EMAIL, Failing, MemorySessions, PASSWORD, Parts, Rig, USER_ID, user,
};
use crate::http::auth_router;

const COOKIE: AuthCookie = AuthCookie {
    standard_max_age: Duration::from_mins(15),
    remember_me_max_age: Duration::from_hours(720),
};

struct App {
    router: Router,
    parts: Rig,
}

fn app(parts: Parts) -> App {
    let rig = parts.rig();
    let state = SignInState {
        handler: Arc::new(rig.handler.clone()),
        cookie: COOKIE,
        clock: Arc::<FakeClock>::clone(&rig.clock),
    };
    App {
        router: auth_router::<SignInState>()
            .split_for_parts()
            .0
            .with_state(state),
        parts: rig,
    }
}

fn post(body: &str) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri("/signin")
        .header(CONTENT_TYPE, "application/json")
        .header("user-agent", "agent/1.0")
        .extension(ClientAddress(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 4))))
        .body(Body::from(body.to_owned()))
        .unwrap()
}

fn credentials(password: &str, remember_me: bool) -> String {
    json!({"email": EMAIL, "password": password, "rememberMe": remember_me}).to_string()
}

async fn send(app: &App, body: &str) -> (Response, Value) {
    let response = app.router.clone().oneshot(post(body)).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (Response::from_parts(parts, Body::empty()), json)
}

#[tokio::test]
async fn the_right_credentials_answer_200_with_tokens_and_the_cookie() {
    let app = app(Parts::default());

    let (response, body) = send(&app, &credentials(PASSWORD, false)).await;

    assert_eq!(response.status(), StatusCode::OK);
    let session = app.parts.sessions.sessions.lock().unwrap()[0].clone();
    assert_eq!(
        body,
        json!({
            "2fa_enabled": false,
            "access_token": format!("jwt:{USER_ID}:{}", session.id),
            "refresh_token": "token-32",
        })
    );
    assert_eq!(
        response.headers()[SET_COOKIE],
        format!(
            "__Host-auth_token=jwt:{USER_ID}:{}; expires=Thu, 01 Jan 1970 00:31:40 GMT; Max-Age=900; path=/; secure; httponly; samesite=lax",
            session.id
        )
        .as_str()
    );
    assert_eq!(session.ip_address, "198.51.100.4");
    assert_eq!(session.user_agent, "agent/1.0");
}

#[tokio::test]
async fn remember_me_lengthens_the_cookie() {
    let app = app(Parts::default());

    let (response, _body) = send(&app, &credentials(PASSWORD, true)).await;

    assert!(
        response.headers()[SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("expires=Sat, 31 Jan 1970 00:16:40 GMT; Max-Age=2592000; path=/;")
    );
}

#[tokio::test]
async fn an_account_with_two_factor_gets_the_pending_session_and_no_cookie() {
    let app = app(Parts {
        users: InMemoryUsers::new().with(user(true, &format!("plain:{PASSWORD}"))),
        ..Parts::default()
    });

    let (response, body) = send(&app, &credentials(PASSWORD, false)).await;

    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.headers().get(SET_COOKIE).is_none());
    let pending = app.parts.sessions.pending.lock().unwrap()[0].id.clone();
    assert_eq!(
        body,
        json!({"2fa_enabled": true, "pending_session_id": pending})
    );
}

#[tokio::test]
async fn wrong_credentials_answer_401_with_the_bearer_challenge() {
    let app = app(Parts::default());

    let (response, body) = send(&app, &credentials("wrong", false)).await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
    assert_eq!(response.headers()[CONTENT_TYPE], "application/problem+json");
    assert_eq!(body["detail"], "Invalid credentials.");
    assert!(response.headers().get(SET_COOKIE).is_none());
}

#[tokio::test]
async fn a_locked_account_answers_423_with_the_wait() {
    let app = app(Parts {
        lockout: CountingLockout::new(0),
        ..Parts::default()
    });

    let (response, body) = send(&app, &credentials(PASSWORD, false)).await;

    assert_eq!(response.status(), StatusCode::LOCKED);
    assert_eq!(response.headers()[RETRY_AFTER], "900");
    assert_eq!(body["detail"], "Account temporarily locked");
}

#[tokio::test]
async fn an_unavailable_lockout_store_answers_503_with_the_wait() {
    let app = app(Parts {
        lockout: CountingLockout {
            failing: true,
            ..CountingLockout::new(3)
        },
        ..Parts::default()
    });

    let (response, _body) = send(&app, &credentials(PASSWORD, false)).await;

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()[RETRY_AFTER], "5");
}

#[tokio::test]
async fn a_failing_store_answers_500() {
    let app = app(Parts {
        sessions: MemorySessions {
            failing: Some(Failing::Sessions),
            ..MemorySessions::default()
        },
        ..Parts::default()
    });

    let (response, _body) = send(&app, &credentials(PASSWORD, false)).await;

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn a_body_that_breaks_the_rules_answers_422_with_every_violation() {
    let app = app(Parts::default());

    let (response, body) = send(&app, "{}").await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let paths: Vec<&str> = body["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|violation| violation["propertyPath"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["email", "password"]);
    assert!(app.parts.sessions.sessions.lock().unwrap().is_empty());
    assert_eq!(app.parts.lockout.count(), 0);
}

#[tokio::test]
async fn a_body_that_is_not_json_answers_400() {
    let app = app(Parts::default());

    let (response, _body) = send(&app, "{not json").await;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_request_without_a_resolved_address_records_an_empty_one() {
    let app = app(Parts::default());
    let request = Request::builder()
        .method(Method::POST)
        .uri("/signin")
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(credentials(PASSWORD, false)))
        .unwrap();

    let response = app.router.clone().oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let session = app.parts.sessions.sessions.lock().unwrap()[0].clone();
    assert_eq!(session.ip_address, "");
    assert_eq!(session.user_agent, "");
}

#[test]
fn the_operation_is_documented_as_the_contract_has_it() {
    let (_router, document) = auth_router::<SignInState>().split_for_parts();
    let document = serde_json::to_value(document).unwrap();
    let operation = &document["paths"]["/signin"]["post"];

    assert_eq!(operation["operationId"], "signin_http");
    assert_eq!(operation["tags"], json!(["Authentication"]));
    assert_eq!(operation["summary"], "Sign in with email and password");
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
    assert_eq!(
        statuses,
        [
            "200", "400", "401", "415", "422", "423", "429", "500", "503"
        ]
    );
}
