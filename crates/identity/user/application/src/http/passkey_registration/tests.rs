use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::header::{CONTENT_TYPE, WWW_AUTHENTICATE};
use axum::http::{Method, Request, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use shared_application::http::ClientAddress;
use std::time::Duration;
use tower::ServiceExt as _;

use user_domain::access_token::Principal;
use user_domain::passkey::PasskeyError;

use super::{PasskeyRegistrationCompleteBody, PasskeyRegistrationState, is_empty_body, router};
use crate::command::passkey_registration::doubles::{
    CHALLENGE_ID, CREDENTIAL_ID, FakeVerifier, Parts, Rig, USER_ID, challenge, service, signed_in,
};
use crate::command::two_factor::doubles::MemoryStore;
use crate::step_up::doubles::step_up;

struct App {
    router: Router,
    rig: Rig,
}

fn app(parts: Parts, with_challenge: bool) -> App {
    let mut rig = parts.rig();
    if with_challenge {
        rig = rig.with_challenge(USER_ID);
    }
    let state = PasskeyRegistrationState {
        handler: Arc::new(rig.handler.clone()),
    };
    App {
        router: router::<PasskeyRegistrationState>()
            .split_for_parts()
            .0
            .with_state(state),
        rig,
    }
}

fn post(path: &str, body: &str, caller: Option<Principal>) -> Request<Body> {
    let mut request = Request::builder()
        .method(Method::POST)
        .uri(path)
        .header(CONTENT_TYPE, "application/json")
        .extension(ClientAddress(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 4))));
    if let Some(principal) = caller {
        request = request.extension(principal);
    }
    request.body(Body::from(body.to_owned())).unwrap()
}

async fn send(app: &App, path: &str, body: &str, caller: Option<Principal>) -> (Response, Value) {
    let response = app
        .router
        .clone()
        .oneshot(post(path, body, caller))
        .await
        .unwrap();
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (Response::from_parts(parts, Body::empty()), json)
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

const OPTIONS: &str = "/passkeys/register/options";
const COMPLETE: &str = "/passkeys/register/complete";

#[tokio::test]
async fn the_first_step_answers_the_challenge_and_the_options() {
    let app = app(Parts::default(), false);

    for body in ["", "  ", "{}", " { } "] {
        let (response, json) = send(&app, OPTIONS, body, Some(signed_in(USER_ID))).await;

        assert_eq!(response.status(), StatusCode::OK, "{body:?}");
        assert_eq!(json["public_key"]["challenge"], "Y2hhbGxlbmdl");
    }
    assert_eq!(app.rig.challenges.len(), 4);
}

#[tokio::test]
async fn the_first_step_of_a_stale_sign_in_is_a_403_that_asks_to_sign_in_again() {
    let app = app(
        Parts {
            step_up: step_up(
                Some(Duration::from_secs(301)),
                MemoryStore::default(),
                false,
            ),
            ..Parts::default()
        },
        false,
    );

    let (response, json) = send(&app, OPTIONS, "", Some(signed_in(USER_ID))).await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(json["detail"], "Re-authentication required.");
    assert_eq!(app.rig.challenges.len(), 0);
    let events = app.rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].client_ip, Some("198.51.100.4".parse().unwrap()));
}

#[test]
fn the_first_step_documents_the_403_of_a_stale_sign_in() {
    let (_router, document) = router::<PasskeyRegistrationState>().split_for_parts();
    let document = serde_json::to_value(document).unwrap();
    let operation = &document["paths"]["/passkeys/register/options"]["post"];

    assert!(operation["responses"]["403"].is_object());
    assert!(
        operation["description"]
            .as_str()
            .unwrap()
            .contains("recent sign-in")
    );
}

#[tokio::test]
async fn the_first_step_does_not_accept_a_body() {
    let app = app(Parts::default(), false);

    for body in ["[]", r#"{"a":1}"#, "not json", "0"] {
        let (response, json) = send(&app, OPTIONS, body, Some(signed_in(USER_ID))).await;

        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{body:?}");
        assert_eq!(
            json["detail"],
            "This operation does not accept request body content."
        );
    }
    assert_eq!(app.rig.challenges.len(), 0);
}

#[tokio::test]
async fn both_steps_want_a_token() {
    let app = app(Parts::default(), true);

    for (path, body) in [
        (OPTIONS, String::new()),
        (COMPLETE, complete_body(&json!({}))),
    ] {
        let (response, json) = send(&app, path, &body, None).await;

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
        assert_eq!(json["detail"], "Authentication required.");
    }
}

#[tokio::test]
async fn a_token_without_an_account_is_a_401_and_one_without_the_role_a_403() {
    let app = app(Parts::default(), true);
    let stranger = signed_in("00000000-0000-0000-0000-000000000009");

    let (unknown, body) = send(&app, OPTIONS, "", Some(stranger)).await;
    assert_eq!(unknown.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(unknown.headers()[WWW_AUTHENTICATE], "Bearer");
    assert_eq!(body["detail"], "Authentication required.");

    let (forbidden, body) = send(&app, OPTIONS, "", Some(service())).await;
    assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);
    assert_eq!(body["detail"], "Access Denied.");
}

#[tokio::test]
async fn the_second_step_answers_the_credential_id() {
    let app = app(Parts::default(), true);

    let (response, body) = send(
        &app,
        COMPLETE,
        &complete_body(&json!({"label": "Laptop"})),
        Some(signed_in(USER_ID)),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body, json!({"credential_id": CREDENTIAL_ID}));
    assert_eq!(app.rig.credentials.all()[0].label, "Laptop");
    let events = app.rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].client_ip, Some("198.51.100.4".parse().unwrap()));
}

#[tokio::test]
async fn the_second_step_reports_broken_properties_with_422() {
    let app = app(Parts::default(), true);

    for body in [
        json!({"challengeId": "", "credential": {"a": 1}}).to_string(),
        json!({"challengeId": CHALLENGE_ID, "credential": {}}).to_string(),
        json!({"challengeId": CHALLENGE_ID}).to_string(),
        complete_body(&json!({"label": "x".repeat(101)})),
    ] {
        let (response, _) = send(&app, COMPLETE, &body, Some(signed_in(USER_ID))).await;

        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{body}"
        );
    }
}

#[tokio::test]
async fn an_unknown_field_or_a_broken_body_is_a_400() {
    let app = app(Parts::default(), true);

    for body in [
        complete_body(&json!({"extra": 1})),
        complete_body(&json!({"credential": "text"})),
        complete_body(&json!({"credential": null})),
        "not json".to_owned(),
    ] {
        let (response, _) = send(&app, COMPLETE, &body, Some(signed_in(USER_ID))).await;

        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{body}");
    }
}

#[tokio::test]
async fn a_challenge_of_another_user_is_a_401() {
    let other_id = "00000000-0000-0000-0000-000000000009";
    let app = app(
        Parts {
            users: test_support::users::InMemoryUsers::new()
                .with(test_support::users::record(USER_ID, "ann@example.com"))
                .with(test_support::users::record(other_id, "bob@example.com")),
            ..Parts::default()
        },
        true,
    );
    let other = signed_in(other_id);

    let (response, body) = send(&app, COMPLETE, &complete_body(&json!({})), Some(other)).await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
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
            COMPLETE,
            &complete_body(&json!({})),
            Some(signed_in(USER_ID)),
        )
        .await;

        assert_eq!(response.status(), status);
    }
}

#[tokio::test]
async fn a_credential_that_is_stored_already_is_a_409() {
    let app = app(Parts::default(), true);
    let caller = Some(signed_in(USER_ID));
    send(&app, COMPLETE, &complete_body(&json!({})), caller.clone()).await;
    app.rig
        .challenges
        .rows
        .lock()
        .unwrap()
        .push(challenge(USER_ID));

    let (response, body) = send(&app, COMPLETE, &complete_body(&json!({})), caller).await;

    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(body["detail"], "Passkey credential is already registered.");
}

#[test]
fn only_nothing_or_the_empty_object_is_an_empty_body() {
    assert!(is_empty_body(b""));
    assert!(is_empty_body(b" \n"));
    assert!(is_empty_body(b"{}"));
    assert!(is_empty_body(b"{ }"));
    assert!(!is_empty_body(b"[]"));
    assert!(!is_empty_body(b"null"));
    assert!(!is_empty_body(br#"{"a":null}"#));
    assert!(!is_empty_body(b"{"));
    assert!(!is_empty_body(&[0xFF, 0xFE]));
}

#[test]
fn the_credential_body_hides_the_credential_in_debug_and_defaults_to_nothing() {
    let body: PasskeyRegistrationCompleteBody =
        serde_json::from_value(json!({"challengeId": "c", "credential": {"secret": 1}})).unwrap();
    let text = format!("{body:?}");
    assert!(text.contains('c') && !text.contains("secret"), "{text}");

    let empty: PasskeyRegistrationCompleteBody = serde_json::from_value(json!({})).unwrap();
    assert_eq!(empty.credential, json!([]));
}

#[test]
fn the_options_body_is_a_closed_empty_object_in_the_contract() {
    use utoipa::{PartialSchema as _, ToSchema as _};

    assert_eq!(
        super::PasskeyRegistrationOptionsBody::name(),
        "EmptyResponse.PasskeyRegistrationOptionsDto"
    );
    let schema = serde_json::to_value(super::PasskeyRegistrationOptionsBody::schema()).unwrap();
    assert_eq!(
        schema,
        json!({"type": "object", "additionalProperties": false})
    );
}

#[test]
fn the_credential_schema_is_the_object_the_contract_documents() {
    let schema = serde_json::to_value(super::credential_schema()).unwrap();
    assert_eq!(
        schema,
        json!({
            "type": "object",
            "description": "The credential the authenticator made, as the browser produced it.",
            "minProperties": 1,
        })
    );
}
