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
use test_support::users::{InMemoryUsers, record};
use tower::ServiceExt as _;

use super::{PasskeySignUpCompleteBody, PasskeySignUpState, router};
use crate::command::passkey_sign_up::doubles::{
    CHALLENGE_ID, CREDENTIAL_ID, FakeVerifier, Parts, Rig, context,
};
use crate::http::sign_in::cookie::AuthCookie;
use crate::testing::{LANGUAGES, send_in};
use user_domain::passkey::PasskeyError;

const COOKIE: AuthCookie = AuthCookie {
    standard_max_age: Duration::from_mins(15),
    remember_me_max_age: Duration::from_hours(720),
};

struct App {
    router: Router,
    rig: Rig,
}

fn app(parts: Parts, with_challenge: bool) -> App {
    let mut rig = parts.rig();
    if with_challenge {
        rig = rig.with_challenge(context());
    }
    let state = PasskeySignUpState {
        handler: Arc::new(rig.handler.clone()),
        cookie: COOKIE,
        clock: Arc::<FakeClock>::clone(&rig.clock),
    };
    App {
        router: router::<PasskeySignUpState>()
            .split_for_parts()
            .0
            .with_state(state),
        rig,
    }
}

fn post(path: &str, body: &str) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(path)
        .header(CONTENT_TYPE, "application/json")
        .header("user-agent", "agent/1.0")
        .extension(ClientAddress(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 4))))
        .body(Body::from(body.to_owned()))
        .unwrap()
}

async fn send(app: &App, path: &str, body: &str) -> (Response, Value) {
    let response = app.router.clone().oneshot(post(path, body)).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (Response::from_parts(parts, Body::empty()), json)
}

fn options_body() -> String {
    json!({"email": "ann@example.com", "initials": "Ann Lee", "displayName": "Ann"}).to_string()
}

fn complete_body(extra: &Value) -> String {
    let mut body = json!({
        "challengeId": CHALLENGE_ID,
        "credential": {"id": CREDENTIAL_ID, "response": {}},
    });
    for (key, value) in extra.as_object().unwrap() {
        body[key] = value.clone();
    }
    body.to_string()
}

#[tokio::test]
async fn the_first_step_answers_the_challenge_and_the_options() {
    let app = app(Parts::default(), false);

    let (response, body) = send(&app, "/passkeys/signup/options", &options_body()).await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body["challenge_id"], app.rig.challenges.only().id);
    assert_eq!(body["public_key"]["challenge"], "Y2hhbGxlbmdl");
}

#[tokio::test]
async fn the_first_step_refuses_a_registered_address_with_409() {
    let app = app(
        Parts {
            users: InMemoryUsers::new().with(record(
                "00000000-0000-0000-0000-000000000009",
                "ann@example.com",
            )),
            ..Parts::default()
        },
        false,
    );

    let (response, body) = send(&app, "/passkeys/signup/options", &options_body()).await;

    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(body["detail"], "Email is already registered.");
}

#[tokio::test]
async fn the_first_step_reports_broken_properties_with_422() {
    let app = app(Parts::default(), false);

    let (response, body) = send(
        &app,
        "/passkeys/signup/options",
        &json!({"email": "", "initials": ""}).to_string(),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body["violations"].as_array().unwrap().len() >= 2);
}

#[tokio::test]
async fn an_unknown_field_or_a_broken_body_is_a_400_in_both_steps() {
    let app = app(Parts::default(), false);

    for (path, body) in [
        (
            "/passkeys/signup/options",
            json!({"email": "a@b.co", "initials": "x", "extra": false}).to_string(),
        ),
        ("/passkeys/signup/options", "not json".to_owned()),
        (
            "/passkeys/signup/complete",
            complete_body(&json!({"extra": 1})),
        ),
        (
            "/passkeys/signup/complete",
            complete_body(&json!({"credential": "text"})),
        ),
        (
            "/passkeys/signup/complete",
            complete_body(&json!({"credential": 7})),
        ),
    ] {
        let (response, _) = send(&app, path, &body).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{path} {body}");
    }
}

#[tokio::test]
async fn the_second_step_answers_the_tokens_and_the_cookie() {
    let app = app(Parts::default(), true);

    let (response, body) = send(
        &app,
        "/passkeys/signup/complete",
        &complete_body(&json!({"label": "Laptop"})),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body["2fa_enabled"], false);
    let access = body["access_token"].as_str().unwrap();
    assert_ne!(access, "");
    assert_ne!(body["refresh_token"].as_str().unwrap(), "");
    let cookie = response.headers()[SET_COOKIE].to_str().unwrap();
    assert!(cookie.contains(access), "{cookie}");
    assert_eq!(app.rig.store.kept().label, "Laptop");
}

#[tokio::test]
async fn the_second_step_reports_broken_properties_with_422() {
    let app = app(Parts::default(), true);

    let (response, _) = send(
        &app,
        "/passkeys/signup/complete",
        &json!({"challengeId": "", "credential": {}}).to_string(),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn a_missing_credential_is_a_422_not_a_400() {
    let app = app(Parts::default(), true);

    let (response, _) = send(
        &app,
        "/passkeys/signup/complete",
        &json!({"challengeId": CHALLENGE_ID}).to_string(),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn an_unknown_challenge_is_a_401_with_the_bearer_challenge() {
    let app = app(Parts::default(), false);

    let (response, body) = send(
        &app,
        "/passkeys/signup/complete",
        &complete_body(&json!({})),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
    assert_eq!(body["detail"], "Invalid or expired passkey challenge.");
}

#[tokio::test]
async fn a_credential_that_does_not_verify_is_a_401_and_a_bad_one_a_400() {
    for (error, status) in [
        (PasskeyError::Rejected, StatusCode::UNAUTHORIZED),
        (
            PasskeyError::BadRequest("Malformed."),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let app = app(
            Parts {
                verifier: FakeVerifier {
                    attestation: Err(error),
                    ..FakeVerifier::default()
                },
                ..Parts::default()
            },
            true,
        );

        let (response, _) = send(
            &app,
            "/passkeys/signup/complete",
            &complete_body(&json!({})),
        )
        .await;

        assert_eq!(response.status(), status);
    }
}

#[tokio::test]
async fn a_failing_store_is_a_500() {
    let app = app(
        Parts {
            answer: Err(user_domain::passkey::PasskeySignUpStoreError::Unavailable),
            ..Parts::default()
        },
        true,
    );

    let (response, _) = send(
        &app,
        "/passkeys/signup/complete",
        &complete_body(&json!({})),
    )
    .await;

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
}

#[test]
fn the_credential_body_hides_the_credential_in_debug_and_defaults_to_nothing() {
    let body: PasskeySignUpCompleteBody =
        serde_json::from_value(json!({"challengeId": "c", "credential": {"secret": 1}})).unwrap();
    let text = format!("{body:?}");
    assert!(text.contains('c') && !text.contains("secret"), "{text}");

    let empty: PasskeySignUpCompleteBody = serde_json::from_value(json!({})).unwrap();
    assert_eq!(empty.credential, json!([]));
}

#[test]
fn the_credential_schema_is_a_described_object_with_a_member() {
    let expected = json!({
        "type": "object",
        "description": "The credential the authenticator made, as the browser produced it.",
        "minProperties": 1
    });

    assert_eq!(
        serde_json::to_value(super::credential_schema()).unwrap(),
        expected
    );
    assert_eq!(
        serde_json::to_value(super::non_empty_object("x")).unwrap(),
        json!({"type": "object", "description": "x", "minProperties": 1})
    );
}

#[test]
fn the_flag_off_schema_is_the_boolean_the_contract_documents() {
    let schema = serde_json::to_value(super::flag_off()).unwrap();
    assert_eq!(
        schema,
        json!({
            "type": "boolean",
            "description": "Always `false`: no second factor is due.",
            "enum": [false],
        })
    );
}

#[tokio::test]
async fn the_second_step_registers_the_account_in_the_language_of_the_request() {
    for (tag, locale) in LANGUAGES {
        let app = app(Parts::default(), true);
        let request = post("/passkeys/signup/complete", &complete_body(&json!({})));

        let status = send_in(app.router, request, tag).await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(app.rig.store.kept().languages, [locale], "{tag}");
    }
}
