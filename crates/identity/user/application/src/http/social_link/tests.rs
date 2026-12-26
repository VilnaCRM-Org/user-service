use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::header::{CACHE_CONTROL, HOST, SET_COOKIE};
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use shared_application::http::ClientAddress;
use test_support::clock::FakeClock;
use tower::ServiceExt as _;
use user_domain::access_token::Principal;
use user_domain::social::SocialIdentity;

use super::{router, two_factor_code};
use crate::command::social_sign_in::doubles::{Flows, Parts, Rig, known_user, profile};
use crate::command::two_factor::doubles::{SESSION_ID, USER_ID, caller};
use crate::http::sign_in::cookie::AuthCookie;
use crate::http::social_link::redirect::LinkRedirect;
use crate::http::social_sign_in::SocialSignInState;
use crate::http::social_sign_in::cookie::FlowCookie;

const URI: &str = "/social-identities/github/link";

struct App {
    router: Router,
    rig: Rig,
}

fn app(parts: Parts) -> App {
    let rig = parts.rig();
    let state = SocialSignInState {
        handler: Arc::new(rig.handler.clone()),
        cookie: AuthCookie {
            standard_max_age: Duration::from_mins(15),
            remember_me_max_age: Duration::from_hours(720),
        },
        flow_cookie: FlowCookie {
            max_age: Duration::from_mins(10),
        },
        clock: Arc::new(FakeClock::at(std::time::SystemTime::UNIX_EPOCH)),
        link_redirect: LinkRedirect::new("https://app.test", "/settings/social"),
    };
    App {
        router: router::<SocialSignInState>()
            .split_for_parts()
            .0
            .with_state(state),
        rig,
    }
}

fn parts() -> Parts {
    let mut parts = Parts::github(profile("gh-1", "known@example.com", true));
    parts.users = parts.users.with(known_user());
    parts.flows = Flows::of(user_domain::social::SocialProvider::Github, true);
    parts
}

async fn post(
    app: &App,
    uri: &str,
    body: &str,
    principal: Option<Principal>,
) -> (StatusCode, axum::http::HeaderMap, Value) {
    let mut request = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(HOST, "api.test")
        .extension(ClientAddress(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 4))));
    if let Some(principal) = principal {
        request = request.extension(principal);
    }
    let request = request.body(Body::from(body.to_owned())).unwrap();
    let response = app.router.clone().oneshot(request).await.unwrap();
    let (head, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    (
        head.status,
        head.headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn a_start_answers_the_authorization_url_and_sets_the_binding_cookie() {
    let app = app(parts());

    let (status, headers, body) = post(&app, URI, "", Some(caller())).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"authorization_url": "https://provider.test/github"})
    );
    assert_eq!(headers[CACHE_CONTROL], "no-store");
    assert_eq!(headers["pragma"], "no-cache");
    assert!(
        headers[SET_COOKIE]
            .to_str()
            .unwrap()
            .starts_with("__Host-oauth_flow_binding=binding-1;")
    );
    let started = app.rig.flows.started.lock().unwrap().clone();
    let [request] = started.as_slice() else {
        panic!("expected one flow");
    };
    assert_eq!(
        request.redirect_uri,
        "http://api.test/api/auth/social/github/callback"
    );
    let link = request.link.clone().unwrap();
    assert_eq!(
        (link.user_id.as_str(), link.session_id.as_str()),
        (USER_ID, SESSION_ID)
    );
}

#[tokio::test]
async fn a_start_without_a_token_is_a_401() {
    let app = app(parts());

    let (status, _, _) = post(&app, URI, "", None).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_token_without_a_session_is_a_401() {
    let app = app(parts());
    let anonymous = Principal::new(USER_ID.to_owned(), None, vec![]);

    let (status, _, body) = post(&app, URI, "", Some(anonymous)).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["detail"], "Session ID not found in token.");
    let events = app.rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].client_ip, Some("198.51.100.4".parse().unwrap()));
}

#[tokio::test]
async fn a_provider_that_is_linked_is_a_409() {
    let parts = parts();
    parts
        .identities
        .identities
        .lock()
        .unwrap()
        .push(SocialIdentity::new(
            "identity-1".to_owned(),
            user_domain::social::SocialProvider::Github,
            "gh-9".to_owned(),
            USER_ID.to_owned(),
            std::time::SystemTime::UNIX_EPOCH,
        ));
    let app = app(parts);

    let (status, _, body) = post(&app, URI, "", Some(caller())).await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error_code"], "provider_already_linked");
}

#[tokio::test]
async fn an_unsupported_provider_is_a_400() {
    let app = app(parts());

    let (status, _, body) = post(&app, "/social-identities/example/link", "", Some(caller())).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error_code"], "unsupported_provider");
}

#[test]
fn the_second_factor_code_is_read_from_a_json_body_only() {
    assert_eq!(
        two_factor_code(br#"{"twoFactorCode":"123456"}"#),
        Some("123456".to_owned())
    );
    assert_eq!(two_factor_code(b""), None);
    assert_eq!(two_factor_code(b"not json"), None);
    assert_eq!(two_factor_code(b"{}"), None);
    assert_eq!(two_factor_code(br#"{"twoFactorCode":123456}"#), None);
}

#[test]
fn the_nul_answer_is_documented_as_a_422_problem() {
    let (_router, document) = router::<SocialSignInState>().split_for_parts();
    let document = serde_json::to_value(document).unwrap();
    let responses = &document["paths"]["/social-identities/{provider}/link"]["post"]["responses"];

    assert!(
        responses["422"]["content"]
            .as_object()
            .unwrap()
            .contains_key("application/problem+json")
    );
}
