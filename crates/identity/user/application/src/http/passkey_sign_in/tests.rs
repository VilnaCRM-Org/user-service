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
use user_domain::passkey::PasskeyError;

use super::{PasskeySignInCompleteBody, PasskeySignInOutput, PasskeySignInState, router};
use crate::command::passkey_sign_in::PasskeySignedIn;
use crate::command::passkey_sign_in::doubles::{
    CHALLENGE_ID, CREDENTIAL_ID, FakeVerifier, Parts, Rig, context, user,
};
use crate::command::sign_in::doubles::CountingLockout;
use crate::command::sign_in::session::IssuedTokens;
use crate::http::sign_in::cookie::AuthCookie;

const COOKIE: AuthCookie = AuthCookie {
    standard_max_age: Duration::from_mins(15),
    remember_me_max_age: Duration::from_hours(720),
};

struct App {
    router: Router,
    rig: Rig,
}

fn app(parts: Parts, remember_me: Option<bool>) -> App {
    let mut rig = parts.rig();
    if let Some(remember_me) = remember_me {
        rig = rig.with_challenge(context(remember_me));
    }
    let state = PasskeySignInState {
        handler: Arc::new(rig.handler.clone()),
        cookie: COOKIE,
        clock: Arc::<FakeClock>::clone(&rig.clock),
    };
    App {
        router: router::<PasskeySignInState>()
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
    let response = app.router.clone().oneshot_post(path, body).await;
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (Response::from_parts(parts, Body::empty()), json)
}

trait OneshotPost {
    async fn oneshot_post(self, path: &str, body: &str) -> Response;
}

impl OneshotPost for Router {
    async fn oneshot_post(self, path: &str, body: &str) -> Response {
        use tower::ServiceExt as _;
        self.oneshot(post(path, body)).await.unwrap()
    }
}

fn options_body() -> String {
    json!({"email": "ann@example.com", "rememberMe": true}).to_string()
}

fn complete_body() -> String {
    json!({
        "challengeId": CHALLENGE_ID,
        "credential": {"id": CREDENTIAL_ID, "response": {}},
    })
    .to_string()
}

#[tokio::test]
async fn the_first_step_answers_the_challenge_and_the_options() {
    let app = app(Parts::default(), None);

    let (response, body) = send(&app, "/passkeys/signin/options", &options_body()).await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body["challenge_id"], app.rig.challenges.only().id);
    assert_eq!(body["public_key"]["challenge"], "Y2hhbGxlbmdl");
    assert!(app.rig.challenges.only().context.remember_me);
}

#[tokio::test]
async fn the_first_step_answers_the_same_shape_for_an_unknown_address() {
    let app = app(Parts::default(), None);

    let (response, body) = send(
        &app,
        "/passkeys/signin/options",
        r#"{"email":"nobody@example.com"}"#,
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body["public_key"]["allowCredentials"], json!([]));
    assert!(!app.rig.challenges.only().context.remember_me);
}

#[tokio::test]
async fn the_first_step_reports_a_broken_address_with_422_and_an_unknown_field_with_400() {
    let app = app(Parts::default(), None);

    let (broken, _) = send(&app, "/passkeys/signin/options", r#"{"email":"nope"}"#).await;
    let (unknown, _) = send(
        &app,
        "/passkeys/signin/options",
        r#"{"email":"ann@example.com","initials":"x"}"#,
    )
    .await;

    assert_eq!(broken.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn the_first_step_fails_with_500_when_the_verifier_does() {
    let app = app(
        Parts {
            verifier: FakeVerifier {
                start_error: Some(PasskeyError::Internal),
                ..FakeVerifier::default()
            },
            ..Parts::default()
        },
        None,
    );

    let (response, _) = send(&app, "/passkeys/signin/options", &options_body()).await;

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn the_second_step_answers_the_tokens_with_the_cookie() {
    let app = app(Parts::default(), Some(false));

    let (response, body) = send(&app, "/passkeys/signin/complete", &complete_body()).await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body["2fa_enabled"], false);
    let access = body["access_token"].as_str().unwrap();
    assert!(access.starts_with("jwt:"));
    assert_eq!(body["refresh_token"], "token-32");
    assert!(body.get("pending_session_id").is_none());
    let cookie = response.headers()[SET_COOKIE].to_str().unwrap();
    assert!(cookie.contains(access), "{cookie}");
    assert!(cookie.contains("Max-Age=900"), "{cookie}");
}

#[tokio::test]
async fn a_remembered_sign_in_gets_the_long_cookie() {
    let app = app(Parts::default(), Some(true));

    let (response, _) = send(&app, "/passkeys/signin/complete", &complete_body()).await;

    let cookie = response.headers()[SET_COOKIE].to_str().unwrap();
    assert!(cookie.contains("Max-Age=2592000"), "{cookie}");
}

#[tokio::test]
async fn an_account_with_two_factor_gets_the_pending_step_and_no_cookie() {
    let app = app(
        Parts {
            users: InMemoryUsers::new().with(user(true)),
            ..Parts::default()
        },
        Some(false),
    );

    let (response, body) = send(&app, "/passkeys/signin/complete", &complete_body()).await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body["2fa_enabled"], true);
    assert_eq!(
        body["pending_session_id"],
        app.rig.sessions.pending.lock().unwrap()[0].id
    );
    assert!(body.get("access_token").is_none());
    assert!(response.headers().get(SET_COOKIE).is_none());
}

#[tokio::test]
async fn the_second_step_refuses_a_challenge_that_is_not_usable_with_401() {
    let app = app(Parts::default(), None);

    let (response, body) = send(&app, "/passkeys/signin/complete", &complete_body()).await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
    assert_eq!(body["detail"], "Invalid or expired passkey challenge.");
}

#[tokio::test]
async fn the_second_step_refuses_a_credential_that_does_not_verify_with_401() {
    let app = app(
        Parts {
            verifier: FakeVerifier {
                assertion: Err(PasskeyError::Rejected),
                ..FakeVerifier::default()
            },
            ..Parts::default()
        },
        Some(false),
    );

    let (response, body) = send(&app, "/passkeys/signin/complete", &complete_body()).await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(body["detail"], "Invalid passkey credential.");
}

#[tokio::test]
async fn the_second_step_refuses_a_locked_account_with_423_and_the_wait() {
    let app = app(
        Parts {
            lockout: CountingLockout::new(0),
            ..Parts::default()
        },
        Some(false),
    );

    let (response, body) = send(&app, "/passkeys/signin/complete", &complete_body()).await;

    assert_eq!(response.status(), StatusCode::LOCKED);
    assert_eq!(response.headers()[RETRY_AFTER], "900");
    assert_eq!(body["detail"], "Account temporarily locked");
}

#[tokio::test]
async fn the_second_step_answers_503_with_the_wait_while_the_lockout_store_is_down() {
    let app = app(
        Parts {
            lockout: CountingLockout {
                failing: true,
                ..CountingLockout::new(3)
            },
            ..Parts::default()
        },
        Some(false),
    );

    let (response, _) = send(&app, "/passkeys/signin/complete", &complete_body()).await;

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()[RETRY_AFTER], "5");
}

#[tokio::test]
async fn the_second_step_reports_broken_properties_with_422_and_a_scalar_credential_with_400() {
    let app = app(Parts::default(), Some(false));

    let (blank, _) = send(
        &app,
        "/passkeys/signin/complete",
        r#"{"challengeId":"","credential":{}}"#,
    )
    .await;
    let (scalar, _) = send(
        &app,
        "/passkeys/signin/complete",
        r#"{"challengeId":"c","credential":"text"}"#,
    )
    .await;
    let (missing, _) = send(&app, "/passkeys/signin/complete", "{}").await;

    assert_eq!(blank.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(scalar.status(), StatusCode::BAD_REQUEST);
    assert_eq!(missing.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[test]
fn the_output_names_the_tokens_or_the_pending_step() {
    let tokens = PasskeySignInOutput::of(&PasskeySignedIn::Tokens {
        tokens: IssuedTokens {
            access_token: "a".to_owned(),
            refresh_token: "r".to_owned(),
        },
        remember_me: false,
    });
    let pending = PasskeySignInOutput::of(&PasskeySignedIn::TwoFactorPending {
        pending_session_id: "p".to_owned(),
    });

    assert_eq!(
        serde_json::to_value(tokens).unwrap(),
        json!({"2fa_enabled": false, "access_token": "a", "refresh_token": "r"})
    );
    assert_eq!(
        serde_json::to_value(pending).unwrap(),
        json!({"2fa_enabled": true, "pending_session_id": "p"})
    );
}

#[test]
fn the_debug_form_of_a_body_shows_no_credential() {
    let body: PasskeySignInCompleteBody =
        serde_json::from_str(r#"{"challengeId":"c","credential":{"secret":1}}"#).unwrap();

    let text = format!("{body:?}");

    assert!(
        text.contains("challenge_id") && !text.contains("secret"),
        "{text}"
    );
}

#[test]
fn the_assertion_schema_is_a_described_object_with_a_member() {
    let schema = serde_json::to_value(super::assertion_schema()).unwrap();

    assert_eq!(
        schema,
        json!({
            "type": "object",
            "description": "The assertion the authenticator made, as the browser produced it.",
            "minProperties": 1
        })
    );
}

#[test]
fn the_sign_in_answer_schema_is_the_one_of_the_contract_documents() {
    let schema = serde_json::to_value(super::sign_in_answer_schema()).unwrap();
    assert_eq!(
        schema,
        json!({
            "oneOf": [
                {
                    "type": "object",
                    "properties": {
                        "2fa_enabled": {"type": "boolean", "enum": [false]},
                        "access_token": {"type": "string"},
                        "refresh_token": {"type": "string"},
                    },
                    "required": ["2fa_enabled", "access_token", "refresh_token"],
                },
                {
                    "type": "object",
                    "properties": {
                        "2fa_enabled": {"type": "boolean", "enum": [true]},
                        "pending_session_id": {"type": "string"},
                    },
                    "required": ["2fa_enabled", "pending_session_id"],
                },
            ],
        })
    );
}
