use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use axum::Router;
use axum::body::Body;
use axum::extract::FromRef;
use axum::http::header::{SET_COOKIE, WWW_AUTHENTICATE};
use axum::http::{Method, Request, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt as _;
use rstest::rstest;
use serde_json::Value;
use shared_application::http::ClientAddress;
use test_support::clock::FakeClock;
use user_domain::access_token::Principal;

use super::SignOutState;
use crate::command::sign_in::doubles::USER_ID;
use crate::command::sign_out::doubles::{Call, FakeSignOut, Rig, SESSION_ID, caller};
use crate::http::sign_out_all::SignOutAllState;
use crate::http::sign_out_router;

#[derive(Clone, FromRef)]
struct State {
    sign_out: SignOutState,
    sign_out_all: SignOutAllState,
}

struct App {
    router: Router,
    rig: Rig,
}

fn app(store: FakeSignOut) -> App {
    let rig = Rig::over(store);
    let clock = Arc::new(FakeClock::at(
        SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_secs(40_000_000))
            .unwrap(),
    ));
    let state = State {
        sign_out: SignOutState {
            handler: Arc::new(rig.sign_out.clone()),
            clock: Arc::<FakeClock>::clone(&clock),
        },
        sign_out_all: SignOutAllState {
            handler: Arc::new(rig.sign_out_all.clone()),
            clock,
        },
    };
    App {
        router: sign_out_router::<State>()
            .split_for_parts()
            .0
            .with_state(state),
        rig,
    }
}

async fn post(app: &App, path: &str, caller: Option<Principal>) -> (Response, String) {
    post_body(app, path, caller, "").await
}

async fn post_body(
    app: &App,
    path: &str,
    caller: Option<Principal>,
    content: impl AsRef<[u8]>,
) -> (Response, String) {
    let mut request = Request::builder()
        .method(Method::POST)
        .uri(path)
        .extension(ClientAddress(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 4))))
        .body(Body::from(content.as_ref().to_vec()))
        .unwrap();
    if let Some(caller) = caller {
        request.extensions_mut().insert(caller);
    }
    let response = tower::ServiceExt::oneshot(app.router.clone(), request)
        .await
        .unwrap();
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    (
        Response::from_parts(parts, Body::empty()),
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

#[tokio::test]
async fn a_signed_in_caller_gets_204_with_the_cookie_cleared() {
    let app = app(FakeSignOut::default());

    let (response, body) = post(&app, "/signout", Some(caller())).await;

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(body, "");
    assert_eq!(
        response.headers()[SET_COOKIE],
        "__Host-auth_token=deleted; expires=Wed, 08 Apr 1970 23:06:39 GMT; Max-Age=0; path=/; secure; httponly; samesite=lax"
    );
}

#[tokio::test]
async fn the_session_of_the_token_is_the_one_signed_out() {
    let app = app(FakeSignOut::default());

    post(&app, "/signout", Some(caller())).await;

    assert!(matches!(
        app.rig.calls().as_slice(),
        [Call::One { session_id, .. }] if session_id == SESSION_ID
    ));
}

#[tokio::test]
async fn a_request_without_a_token_answers_401_and_signs_nothing_out() {
    let app = app(FakeSignOut::default());

    let (response, _) = post(&app, "/signout", None).await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
    assert_eq!(app.rig.calls().len(), 0);
}

#[tokio::test]
async fn a_token_without_a_session_answers_401() {
    let app = app(FakeSignOut::default());
    let without = Principal::new(USER_ID.to_owned(), None, vec!["ROLE_USER".to_owned()]);

    let (response, body) = post(&app, "/signout", Some(without)).await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let problem: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(problem["detail"], "Authentication required.");
}

#[tokio::test]
async fn a_failing_store_answers_500_and_keeps_the_cookie() {
    let app = app(FakeSignOut {
        failing: true,
        ..FakeSignOut::default()
    });

    let (response, _) = post(&app, "/signout", Some(caller())).await;

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(response.headers().get(SET_COOKIE).is_none());
}

#[tokio::test]
async fn every_session_is_signed_out_by_the_all_route_with_the_cookie_cleared() {
    let app = app(FakeSignOut {
        revoked_sessions: 2,
        ..FakeSignOut::default()
    });

    let (response, body) = post(&app, "/signout/all", Some(caller())).await;

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(body, "");
    assert!(
        response.headers()[SET_COOKIE]
            .to_str()
            .unwrap()
            .starts_with("__Host-auth_token=deleted;")
    );
    assert!(matches!(
        app.rig.calls().as_slice(),
        [Call::All { user_id, .. }] if user_id == USER_ID
    ));
}

#[tokio::test]
async fn the_all_route_answers_401_without_a_token() {
    let app = app(FakeSignOut::default());

    let (response, _) = post(&app, "/signout/all", None).await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_all_route_answers_500_when_the_store_fails() {
    let app = app(FakeSignOut {
        failing: true,
        ..FakeSignOut::default()
    });

    let (response, _) = post(&app, "/signout/all", Some(caller())).await;

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(response.headers().get(SET_COOKIE).is_none());
}

#[test]
fn the_router_documents_both_operations_with_the_contract_names() {
    let (_router, document) = sign_out_router::<State>().split_for_parts();
    let document = serde_json::to_value(document).unwrap();

    assert_eq!(
        document["paths"]["/signout"]["post"]["operationId"],
        "signout_http"
    );
    assert_eq!(
        document["paths"]["/signout/all"]["post"]["operationId"],
        "signout_all_http"
    );
    assert!(document["components"]["schemas"]["EmptyResponse.SignOutDto"].is_object());
    assert!(document["components"]["schemas"]["EmptyResponse.SignOutAllDto"].is_object());
}

#[rstest]
#[case("/signout")]
#[case("/signout/all")]
#[tokio::test]
async fn the_audit_names_the_address_of_the_request(#[case] path: &str) {
    let app = app(FakeSignOut {
        revoked_sessions: 1,
        ..FakeSignOut::default()
    });

    post(&app, path, Some(caller())).await;

    let events = app.rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].client_ip, Some("198.51.100.4".parse().unwrap()));
}

#[rstest]
#[case("/signout")]
#[case("/signout/all")]
#[tokio::test]
async fn an_empty_body_or_a_json_object_signs_out(#[case] path: &str) {
    let app = app(FakeSignOut::default());

    for body in [
        "",
        "  \n",
        "{}",
        r#"{"email":"x","password":"y"}"#,
        r#" {"unknown":[1,2]} "#,
    ] {
        let (response, _) = post_body(&app, path, Some(caller()), body).await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT, "{path} {body}");
    }
}

#[rstest]
#[case("/signout")]
#[case("/signout/all")]
#[tokio::test]
async fn a_body_that_is_not_an_object_answers_400_and_signs_nothing_out(#[case] path: &str) {
    let app = app(FakeSignOut::default());

    for (body, detail) in [
        ("null", "The request body must be a JSON object."),
        ("[null]", "The request body must be a JSON object."),
        ("\"text\"", "The request body must be a JSON object."),
        ("12", "The request body must be a JSON object."),
        ("true", "The request body must be a JSON object."),
        ("not json", "Invalid JSON body."),
        ("{\"a\":", "Invalid JSON body."),
    ] {
        let (response, text) = post_body(&app, path, Some(caller()), body).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{path} {body}");
        assert!(
            response.headers().get(SET_COOKIE).is_none(),
            "{path} {body}"
        );
        let problem: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(problem["detail"], detail, "{path} {body}");
        assert_eq!(problem["status"], 400);
    }
    assert_eq!(app.rig.calls().len(), 0);
}

#[rstest]
#[case("/signout")]
#[case("/signout/all")]
#[tokio::test]
async fn a_body_that_is_not_valid_utf8_answers_400_and_signs_nothing_out(#[case] path: &str) {
    let app = app(FakeSignOut::default());

    let (response, text) = post_body(&app, path, Some(caller()), b"{\"a\":\"\xff\"}").await;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{path}");
    assert!(response.headers().get(SET_COOKIE).is_none(), "{path}");
    let problem: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(problem["detail"], "Invalid JSON body.", "{path}");
    assert_eq!(app.rig.calls().len(), 0);
}

#[test]
fn the_body_is_documented_as_the_schema_alone_and_optional() {
    let (_router, document) = sign_out_router::<State>().split_for_parts();
    let document = serde_json::to_value(document).unwrap();

    for path in ["/signout", "/signout/all"] {
        let body = &document["paths"][path]["post"]["requestBody"];
        assert!(body.get("required").is_none(), "{path}");
        let reference = if path == "/signout" {
            "#/components/schemas/EmptyResponse.SignOutDto"
        } else {
            "#/components/schemas/EmptyResponse.SignOutAllDto"
        };
        let content = body["content"].as_object().unwrap();
        assert!(!content.is_empty(), "{path}");
        for (media_type, media) in content {
            assert!(media["schema"]["oneOf"].is_null(), "{path} {media_type}");
            assert_eq!(media["schema"]["$ref"], reference, "{path} {media_type}");
        }
    }
}
