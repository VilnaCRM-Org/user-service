use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::header::{CONTENT_TYPE, WWW_AUTHENTICATE};
use axum::http::{Method, Request, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use shared_application::http::ClientAddress;
use test_support::users::record;
use tower::ServiceExt as _;
use user_domain::access_token::Principal;
use user_domain::user::UserRecord;

use super::{PasskeyManagementState, PasskeyOutput, router};
use crate::command::passkey_management::PasskeySummary;
use crate::command::passkey_management::doubles::{
    EMAIL, OTHER_USER, Parts, Rig, USER_ID, passkey, service, signed_in,
};
use crate::command::passkey_registration::doubles::MemoryCredentials;
use crate::command::passkey_sign_in::doubles::start;
use crate::command::two_factor::doubles::{CODE, ENCRYPTED, MemoryStore};
use crate::step_up::doubles::step_up;

struct App {
    router: Router,
    rig: Rig,
}

fn app(parts: Parts) -> App {
    let rig = parts.rig().with([
        passkey("row-1", USER_ID, "cred-1"),
        passkey("row-2", USER_ID, "cred-2"),
        passkey("row-3", OTHER_USER, "cred-3"),
    ]);
    let state = PasskeyManagementState {
        handler: Arc::new(rig.handler.clone()),
    };
    App {
        router: router::<PasskeyManagementState>()
            .split_for_parts()
            .0
            .with_state(state),
        rig,
    }
}

fn request(method: Method, path: &str, body: &str, caller: Option<Principal>) -> Request<Body> {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header(CONTENT_TYPE, "application/json")
        .extension(ClientAddress(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 4))));
    if let Some(principal) = caller {
        request = request.extension(principal);
    }
    request.body(Body::from(body.to_owned())).unwrap()
}

async fn send(app: &App, request: Request<Body>) -> (Response, Value) {
    let response = app.router.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (Response::from_parts(parts, Body::empty()), json)
}

async fn get(app: &App, caller: Option<Principal>) -> (Response, Value) {
    send(app, request(Method::GET, "/passkeys", "", caller)).await
}

async fn delete(app: &App, id: &str, body: &str, caller: Option<Principal>) -> (Response, Value) {
    send(
        app,
        request(Method::DELETE, &format!("/passkeys/{id}"), body, caller),
    )
    .await
}

fn with_two_factor() -> Parts {
    Parts {
        user: UserRecord {
            two_factor_enabled: true,
            two_factor_secret: Some(ENCRYPTED.to_owned()),
            ..record(USER_ID, EMAIL)
        },
        ..Parts::default()
    }
}

#[tokio::test]
async fn the_list_answers_the_passkeys_of_the_caller_without_the_key_or_the_counter() {
    let app = app(Parts::default());
    app.rig.credentials.rows.lock().unwrap()[1].last_used_at =
        Some(start() + Duration::from_secs(60));

    let (response, json) = get(&app, Some(signed_in(USER_ID))).await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        json,
        json!([
            {"id": "row-1", "label": "Phone", "createdAt": "2023-11-14T22:13:20Z"},
            {
                "id": "row-2", "label": "Phone", "createdAt": "2023-11-14T22:13:20Z",
                "lastUsedAt": "2023-11-14T22:14:20Z"
            },
        ])
    );
    let text = json.to_string();
    for secret in [
        "publicKey",
        "signCount",
        "counter",
        "cred-1",
        "credentialId",
    ] {
        assert!(!text.contains(secret), "{secret}");
    }
}

#[tokio::test]
async fn both_routes_want_a_token_and_the_user_role() {
    let app = app(Parts::default());

    let (anonymous, _) = get(&app, None).await;
    let (anonymous_delete, _) = delete(&app, "row-1", "", None).await;
    let (forbidden, _) = get(&app, Some(service())).await;
    let (forbidden_delete, _) = delete(&app, "row-1", "", Some(service())).await;

    for response in [&anonymous, &anonymous_delete] {
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
    }
    for response in [&forbidden, &forbidden_delete] {
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    assert_eq!(app.rig.credentials.all().len(), 3);
}

#[tokio::test]
async fn the_owner_removes_a_passkey_and_gets_204_without_a_body() {
    let app = app(Parts::default());

    let (response, json) = delete(&app, "row-1", "", Some(signed_in(USER_ID))).await;

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(json, Value::Null);
    let remaining: Vec<String> = app
        .rig
        .credentials
        .all()
        .into_iter()
        .map(|credential| credential.id)
        .collect();
    assert_eq!(remaining, ["row-2", "row-3"]);
    let events = app.rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].client_ip, Some("198.51.100.4".parse().unwrap()));
    assert_eq!(app.rig.messages().len(), 1);
}

#[tokio::test]
async fn a_passkey_of_another_user_and_an_unknown_one_answer_the_same_404() {
    let app = app(Parts::default());

    let (foreign, foreign_body) = delete(&app, "row-3", "", Some(signed_in(USER_ID))).await;
    let (unknown, unknown_body) = delete(&app, "no-such-row", "", Some(signed_in(USER_ID))).await;

    assert_eq!(foreign.status(), StatusCode::NOT_FOUND);
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
    assert_eq!(foreign_body, unknown_body);
    assert_eq!(app.rig.credentials.all().len(), 3);
}

#[tokio::test]
async fn a_stale_sign_in_is_a_403_that_asks_to_sign_in_again() {
    let app = app(Parts {
        step_up: step_up(
            Some(Duration::from_secs(301)),
            MemoryStore::default(),
            false,
        ),
        ..Parts::default()
    });

    let (response, json) = delete(&app, "row-1", "", Some(signed_in(USER_ID))).await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(json["detail"], "Re-authentication required.");
    assert_eq!(app.rig.credentials.all().len(), 3);
}

#[tokio::test]
async fn the_second_factor_travels_in_the_json_body() {
    let app = app(with_two_factor());

    let (missing, _) = delete(&app, "row-1", "", Some(signed_in(USER_ID))).await;
    let (wrong, wrong_json) = delete(
        &app,
        "row-1",
        r#"{"twoFactorCode":"000000"}"#,
        Some(signed_in(USER_ID)),
    )
    .await;
    let (done, _) = delete(
        &app,
        "row-1",
        &json!({"twoFactorCode": CODE}).to_string(),
        Some(signed_in(USER_ID)),
    )
    .await;

    assert_eq!(missing.status(), StatusCode::FORBIDDEN);
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(wrong_json["detail"], "Invalid two-factor code.");
    assert_eq!(done.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn the_last_way_to_sign_in_is_a_409() {
    let app = app(Parts {
        user: UserRecord {
            has_password: Some(false),
            ..record(USER_ID, EMAIL)
        },
        ..Parts::default()
    });
    app.rig
        .credentials
        .rows
        .lock()
        .unwrap()
        .retain(|credential| credential.id != "row-2");

    let (response, json) = delete(&app, "row-1", "", Some(signed_in(USER_ID))).await;

    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(json["detail"], "error.last-sign-in-method");
}

#[tokio::test]
async fn a_failing_store_is_a_500() {
    let app = app(Parts {
        credentials: MemoryCredentials {
            delete_failing: true,
            ..Default::default()
        },
        ..Parts::default()
    });

    let (response, _) = delete(&app, "row-1", "", Some(signed_in(USER_ID))).await;

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
}

#[test]
fn a_summary_becomes_an_output_with_rfc_3339_dates() {
    let output = PasskeyOutput::from(PasskeySummary {
        id: "row".to_owned(),
        label: "Key".to_owned(),
        created_at: start(),
        last_used_at: None,
    });

    assert_eq!(output.created_at, "2023-11-14T22:13:20Z");
    assert_eq!(output.last_used_at, None);
}

#[test]
fn the_routes_document_the_operations_and_their_statuses() {
    let (_router, document) = router::<PasskeyManagementState>().split_for_parts();
    let document = serde_json::to_value(document).unwrap();
    let statuses = |operation: &Value| {
        let mut keys: Vec<&str> = operation["responses"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        keys.join(",")
    };
    let list = &document["paths"]["/passkeys"]["get"];
    let remove = &document["paths"]["/passkeys/{id}"]["delete"];

    assert_eq!(list["operationId"], "passkey_list_http");
    assert_eq!(statuses(list), "200,401,403,500");
    assert_eq!(remove["operationId"], "passkey_delete_http");
    assert_eq!(statuses(remove), "204,401,403,404,409,423,500");
    assert!(remove["requestBody"]["content"]["application/json"].is_object());
}
