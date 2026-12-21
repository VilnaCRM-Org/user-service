use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::header::{CONTENT_TYPE, SET_COOKIE, WWW_AUTHENTICATE};
use axum::http::{Method, Request, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use shared_application::http::ClientAddress;
use test_support::clock::FakeClock;
use tower::ServiceExt as _;

use super::CompleteTwoFactorState;
use crate::command::complete_two_factor::doubles::{Failing, PENDING_ID, Parts, Rig};
use crate::command::two_factor::doubles::{CODE, USER_ID};
use crate::http::complete_two_factor_router;
use crate::http::sign_in::cookie::AuthCookie;

const COOKIE: AuthCookie = AuthCookie {
    standard_max_age: Duration::from_mins(15),
    remember_me_max_age: Duration::from_hours(720),
};

struct App {
    router: Router,
    rig: Rig,
}

fn app_with(parts: Parts, cookie: AuthCookie) -> App {
    let rig = parts.rig();
    let state = CompleteTwoFactorState {
        handler: Arc::new(rig.handler.clone()),
        cookie,
        clock: Arc::<FakeClock>::clone(&rig.clock),
    };
    App {
        router: complete_two_factor_router::<CompleteTwoFactorState>()
            .split_for_parts()
            .0
            .with_state(state),
        rig,
    }
}

fn app(parts: Parts) -> App {
    app_with(parts, COOKIE)
}

fn post(body: &str) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri("/signin/2fa")
        .header(CONTENT_TYPE, "application/json")
        .header("user-agent", "agent/1.0")
        .extension(ClientAddress(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 4))))
        .body(Body::from(body.to_owned()))
        .unwrap()
}

fn code(code: &str) -> String {
    json!({"pendingSessionId": PENDING_ID, "twoFactorCode": code}).to_string()
}

async fn send(app: &App, body: &str) -> (Response, Value) {
    let response = app.router.clone().oneshot(post(body)).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (Response::from_parts(parts, Body::empty()), json)
}

#[tokio::test]
async fn a_valid_totp_code_answers_200_with_the_tokens_and_the_cookie() {
    let app = app(Parts::pending(false));

    let (response, body) = send(&app, &code(CODE)).await;

    assert_eq!(response.status(), StatusCode::OK);
    let session = app.rig.sessions.sessions.lock().unwrap()[0].clone();
    assert_eq!(
        body,
        json!({
            "2fa_enabled": true,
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
async fn remember_me_of_the_first_factor_lengthens_the_cookie() {
    let app = app(Parts::pending(true));

    let (response, _body) = send(&app, &code(CODE)).await;

    assert!(
        response.headers()[SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("expires=Sat, 31 Jan 1970 00:16:40 GMT; Max-Age=2592000; path=/;")
    );
}

#[tokio::test]
async fn a_recovery_code_with_few_codes_left_adds_the_count_and_the_warning() {
    let app = app(Parts::pending(false));
    for index in 0..8 {
        app.rig.store.put(
            &format!("code-{index}"),
            &format!("AAAA-{index:04}"),
            index < 6,
        );
    }

    let (response, body) = send(&app, &code("AAAA-0006")).await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body["recovery_codes_remaining"], 1);
    assert_eq!(
        body["warning"],
        "Only 1 recovery code(s) remaining. Regenerate soon."
    );
}

#[tokio::test]
async fn a_wrong_code_answers_401_with_the_bearer_challenge_and_keeps_the_step() {
    let app = app(Parts::pending(false));

    let (response, body) = send(&app, &code("000000")).await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
    assert!(response.headers().get(SET_COOKIE).is_none());
    assert_eq!(response.headers()[CONTENT_TYPE], "application/problem+json");
    assert_eq!(body["detail"], "Invalid two-factor code.");
    assert!(app.rig.sessions.step(PENDING_ID).is_some());
}

#[tokio::test]
async fn an_unknown_step_answers_401() {
    let app = app(Parts::pending(false));
    let unknown = json!({"pendingSessionId": "invalid-session-id", "twoFactorCode": CODE});

    let (response, body) = send(&app, &unknown.to_string()).await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
    assert_eq!(body["detail"], "Invalid or expired two-factor session.");
}

#[tokio::test]
async fn a_failing_store_answers_500_without_the_cause() {
    let mut parts = Parts::pending(false);
    parts.sessions.failing = Some(Failing::Find);
    let app = app(parts);

    let (response, body) = send(&app, &code(CODE)).await;

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(body["detail"], "Internal Server Error");
}

#[tokio::test]
async fn a_body_that_breaks_the_rules_answers_422_with_every_violation() {
    let app = app(Parts::pending(false));

    let (response, body) = send(&app, "{}").await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let paths: Vec<&str> = body["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|violation| violation["propertyPath"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["pendingSessionId", "twoFactorCode"]);
    assert!(app.rig.sessions.step(PENDING_ID).is_some());
}

#[tokio::test]
async fn a_code_of_another_shape_answers_422_before_the_step_is_read() {
    let app = app(Parts::pending(false));

    let (response, body) = send(&app, &code("not-valid")).await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["violations"][0]["message"], "two.factor.code.invalid");
    assert_eq!(
        app.rig.sessions.step(PENDING_ID).unwrap().failed_attempts,
        0
    );
}

#[tokio::test]
async fn a_body_that_is_not_json_answers_400() {
    let app = app(Parts::pending(false));

    let (response, _body) = send(&app, "{not json").await;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_cookie_that_cannot_be_written_is_left_out() {
    let app = app_with(
        Parts::pending(false),
        AuthCookie {
            standard_max_age: Duration::MAX,
            remember_me_max_age: Duration::MAX,
        },
    );

    let (response, body) = send(&app, &code(CODE)).await;

    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.headers().get(SET_COOKIE).is_none());
    assert_eq!(body["2fa_enabled"], true);
}

#[test]
fn the_operation_is_documented_as_the_contract_has_it() {
    let (_router, document) =
        complete_two_factor_router::<CompleteTwoFactorState>().split_for_parts();
    let document = serde_json::to_value(document).unwrap();
    let operation = &document["paths"]["/signin/2fa"]["post"];

    assert_eq!(operation["operationId"], "signin_2fa_http");
    assert_eq!(operation["tags"], json!(["Authentication"]));
    assert_eq!(operation["summary"], "Complete two-factor sign in");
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
        ["200", "400", "401", "415", "422", "423", "500", "503"]
    );
}

#[test]
fn the_output_omits_the_recovery_fields_without_a_warning() {
    use crate::command::complete_two_factor::Completed;
    use crate::command::sign_in::session::IssuedTokens;

    let output = super::CompleteTwoFactorOutput::of(&Completed {
        tokens: IssuedTokens {
            access_token: "a".to_owned(),
            refresh_token: "r".to_owned(),
        },
        remember_me: false,
        recovery_codes_remaining: None,
        warning: None,
    });

    assert_eq!(
        serde_json::to_value(output).unwrap(),
        json!({"2fa_enabled": true, "access_token": "a", "refresh_token": "r"})
    );
}
