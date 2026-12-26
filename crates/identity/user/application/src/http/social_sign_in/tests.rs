use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::header::{CACHE_CONTROL, COOKIE, HOST, LOCATION, RETRY_AFTER, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue, Method, Request, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use shared_application::http::ClientAddress;
use test_support::clock::FakeClock;
use tower::ServiceExt as _;
use user_domain::social::{SocialFlowError, SocialProvider};
use user_domain::user::UserRecord;

use super::cookie::FlowCookie;
use super::{SocialSignInState, cookie_value, router, scheme_and_host};
use crate::command::sign_in::doubles::USER_ID as SIGNED_IN_ID;
use crate::command::social_sign_in::doubles::{
    BINDING, CODE, EMAIL, FlowFault, Flows, Parts, Rig, STATE, USER_ID, known_user, profile,
};
use crate::http::sign_in::cookie::AuthCookie;
use crate::http::social_link::redirect::LinkRedirect;

const COOKIE_LIFETIME: AuthCookie = AuthCookie {
    standard_max_age: Duration::from_mins(15),
    remember_me_max_age: Duration::from_hours(720),
};

struct App {
    router: Router,
    rig: Rig,
}

fn app(parts: Parts) -> App {
    let rig = parts.rig();
    let state = SocialSignInState {
        handler: Arc::new(rig.handler.clone()),
        cookie: COOKIE_LIFETIME,
        flow_cookie: FlowCookie {
            max_age: Duration::from_mins(10),
        },
        clock: Arc::new(FakeClock::at(std::time::SystemTime::UNIX_EPOCH)),
        link_redirect: LinkRedirect::new("https://app.test/", "/settings/social"),
    };
    App {
        router: router::<SocialSignInState>()
            .split_for_parts()
            .0
            .with_state(state),
        rig,
    }
}

fn github(verified: bool) -> Parts {
    Parts::github(profile("gh-1", EMAIL, verified))
}

fn get(uri: &str, cookie: Option<&str>) -> Request<Body> {
    let mut request = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header("user-agent", "agent/1.0")
        .header(HOST, "api.test")
        .extension(ClientAddress(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 4))));
    if let Some(cookie) = cookie {
        request = request.header(COOKIE, cookie);
    }
    request.body(Body::empty()).unwrap()
}

async fn send(app: &App, request: Request<Body>) -> (Response, Value) {
    let response = app.router.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (Response::from_parts(parts, Body::empty()), json)
}

fn callback_uri() -> String {
    format!("/auth/social/github/callback?code={CODE}&state={STATE}")
}

fn binding_cookie() -> String {
    format!("__Host-oauth_flow_binding={BINDING}")
}

#[tokio::test]
async fn the_initiate_endpoint_redirects_with_the_binding_cookie() {
    let app = app(github(true));

    let (response, _) = send(&app, get("/auth/social/github", None)).await;

    assert_eq!(response.status(), StatusCode::FOUND);
    assert_eq!(response.headers()[LOCATION], "https://provider.test/github");
    assert_eq!(response.headers()[CACHE_CONTROL], "no-store");
    assert_eq!(
        response.headers()[SET_COOKIE],
        "__Host-oauth_flow_binding=binding-1; expires=Thu, 01 Jan 1970 00:10:00 GMT; Max-Age=600; path=/; secure; httponly; samesite=lax"
    );
    let started = app.rig.flows.started.lock().unwrap().clone();
    assert_eq!(
        started[0].redirect_uri,
        "http://api.test/api/auth/social/github/callback"
    );
}

#[tokio::test]
async fn the_initiate_endpoint_refuses_an_unsupported_provider() {
    let mut parts = github(true);
    parts.flows.fault = FlowFault::Start(SocialFlowError::UnsupportedProvider);
    let app = app(parts);

    let (response, body) = send(&app, get("/auth/social/example", None)).await;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(body["error_code"], "unsupported_provider");
}

#[tokio::test]
async fn the_initiate_endpoint_fails_closed_while_the_store_is_down() {
    let mut parts = github(true);
    parts.flows.fault = FlowFault::Start(SocialFlowError::StateStoreUnavailable {
        retry_after: Duration::from_secs(1),
    });
    let app = app(parts);

    let (response, _) = send(&app, get("/auth/social/github", None)).await;

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()[RETRY_AFTER], "1");
}

#[tokio::test]
async fn a_new_account_gets_tokens_and_the_auth_cookie() {
    let app = app(github(true));

    let (response, body) = send(&app, get(&callback_uri(), Some(&binding_cookie()))).await;

    assert_eq!(response.status(), StatusCode::OK);
    let session = app.rig.sessions.sessions.lock().unwrap()[0].clone();
    assert_eq!(
        body,
        json!({
            "2fa_enabled": false,
            "access_token": format!("jwt:{}:{}", session.user_id, session.id),
            "refresh_token": "token-32",
        })
    );
    assert_eq!(response.headers()[CACHE_CONTROL], "no-store");
    assert_eq!(response.headers()["pragma"], "no-cache");
    let cookie = response.headers()[SET_COOKIE].to_str().unwrap();
    assert!(cookie.starts_with("__Host-auth_token=jwt:"));
    assert!(cookie.contains("Max-Age=900"));
    assert_ne!(session.user_id, SIGNED_IN_ID);
}

#[tokio::test]
async fn a_user_with_two_factor_gets_the_pending_session_and_no_cookie() {
    let mut parts = github(true);
    parts.users = parts.users.with(UserRecord {
        two_factor_enabled: true,
        ..known_user()
    });
    let app = app(parts);

    let (response, body) = send(&app, get(&callback_uri(), Some(&binding_cookie()))).await;

    assert_eq!(response.status(), StatusCode::OK);
    let pending = app.rig.sessions.pending.lock().unwrap()[0].clone();
    assert_eq!(
        body,
        json!({"2fa_enabled": true, "pending_session_id": pending.id})
    );
    assert_eq!(pending.user_id, USER_ID);
    assert!(response.headers().get(SET_COOKIE).is_none());
}

#[tokio::test]
async fn a_replayed_callback_is_an_invalid_state() {
    let app = app(github(true));
    send(&app, get(&callback_uri(), Some(&binding_cookie()))).await;

    let (response, body) = send(&app, get(&callback_uri(), Some(&binding_cookie()))).await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error_code"], "invalid_state");
}

#[tokio::test]
async fn missing_parameters_are_a_400() {
    let app = app(github(true));
    let cases = [
        (
            format!("/auth/social/github/callback?state={STATE}"),
            Some(binding_cookie()),
        ),
        (
            format!("/auth/social/github/callback?code={CODE}"),
            Some(binding_cookie()),
        ),
        (callback_uri(), None),
        (
            format!("/auth/social/github/callback?error=server_error&state={STATE}"),
            Some(binding_cookie()),
        ),
    ];
    for (uri, cookie) in cases {
        let (response, body) = send(&app, get(&uri, cookie.as_deref())).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(body["error_code"], "missing_oauth_parameters");
    }
    assert!(app.rig.flows.consumed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_refused_consent_screen_consumes_the_state_and_is_a_400() {
    let app = app(github(true));
    let uri = format!("/auth/social/github/callback?error=access_denied&state={STATE}");

    let (response, body) = send(&app, get(&uri, Some(&binding_cookie()))).await;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(body["error_code"], "missing_oauth_parameters");
    assert_eq!(app.rig.flows.consumed.lock().unwrap().len(), 1);
    let (again, body) = send(&app, get(&uri, Some(&binding_cookie()))).await;
    assert_eq!(again.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error_code"], "invalid_state");
}

fn link_app() -> App {
    let mut parts = github(true);
    parts.flows = Flows::of(SocialProvider::Github, true);
    parts.users = parts.users.with(known_user());
    app(parts)
}

#[tokio::test]
async fn a_link_flow_redirects_to_the_frontend_and_issues_no_token() {
    let app = link_app();

    let (response, body) = send(&app, get(&callback_uri(), Some(&binding_cookie()))).await;

    assert_eq!(response.status(), StatusCode::FOUND);
    assert_eq!(
        response.headers()[LOCATION],
        "https://app.test/settings/social?social_link=linked&provider=github"
    );
    assert_eq!(response.headers()[CACHE_CONTROL], "no-store");
    assert_eq!(response.headers()["pragma"], "no-cache");
    assert!(response.headers().get(SET_COOKIE).is_none());
    assert_eq!(body, Value::Null);
    assert!(app.rig.sessions.sessions.lock().unwrap().is_empty());
    assert_eq!(app.rig.identities.identities.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_refused_consent_screen_of_a_link_redirects_with_cancelled() {
    let app = link_app();
    let uri = format!("/auth/social/github/callback?error=access_denied&state={STATE}");

    let (response, _) = send(&app, get(&uri, Some(&binding_cookie()))).await;

    assert_eq!(response.status(), StatusCode::FOUND);
    assert_eq!(
        response.headers()[LOCATION],
        "https://app.test/settings/social?social_link=cancelled&provider=github"
    );
}

#[tokio::test]
async fn the_audit_of_a_refused_link_names_the_address_of_the_callback() {
    let mut parts = github(true);
    parts.flows = Flows::of(SocialProvider::Github, true);
    parts.users = parts.users.with(UserRecord {
        confirmed: false,
        ..known_user()
    });
    let app = app(parts);

    let (response, _) = send(&app, get(&callback_uri(), Some(&binding_cookie()))).await;

    assert_eq!(
        response.headers()[LOCATION],
        "https://app.test/settings/social?social_link=account_unconfirmed&provider=github"
    );
    let events = app.rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].client_ip, Some("198.51.100.4".parse().unwrap()));
}

#[tokio::test]
async fn a_link_flow_that_fails_without_a_result_code_is_a_problem() {
    let mut parts = github(true);
    parts.flows = Flows::of(SocialProvider::Github, true);
    parts.users = parts.users.with(known_user());
    parts.exchange = Err(SocialFlowError::InvalidState);
    let app = app(parts);

    let (response, body) = send(&app, get(&callback_uri(), Some(&binding_cookie()))).await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error_code"], "invalid_state");
}

#[tokio::test]
async fn a_state_of_another_provider_is_a_400() {
    let mut parts = github(true);
    parts.flows = Flows::of(SocialProvider::Google, false);
    let app = app(parts);

    let (response, body) = send(&app, get(&callback_uri(), Some(&binding_cookie()))).await;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(body["error_code"], "provider_mismatch");
}

#[tokio::test]
async fn an_unverified_address_is_a_422() {
    let app = app(github(false));

    let (response, body) = send(&app, get(&callback_uri(), Some(&binding_cookie()))).await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error_code"], "unverified_provider_email");
}

#[tokio::test]
async fn the_cookie_is_found_among_others() {
    let mut headers = HeaderMap::new();
    headers.append(
        COOKIE,
        HeaderValue::from_static("a=1; __Host-oauth_flow_binding=xyz; b=2"),
    );

    assert_eq!(cookie_value(&headers, "__Host-oauth_flow_binding"), "xyz");
    assert_eq!(cookie_value(&headers, "missing"), "");
    assert_eq!(cookie_value(&HeaderMap::new(), "a"), "");
}

#[test]
fn the_scheme_and_host_come_from_the_request() {
    let mut headers = HeaderMap::new();
    assert_eq!(scheme_and_host(&headers), "http://localhost");
    headers.insert(HOST, HeaderValue::from_static("api.example.com"));
    headers.insert("x-forwarded-proto", HeaderValue::from_static("https"));
    assert_eq!(scheme_and_host(&headers), "https://api.example.com");
    headers.insert("x-forwarded-proto", HeaderValue::from_static("ftp"));
    assert_eq!(scheme_and_host(&headers), "http://api.example.com");
}

#[tokio::test]
async fn an_unknown_client_address_is_the_unspecified_one() {
    let app = app(github(true));
    let request = Request::builder()
        .uri(callback_uri())
        .header(COOKIE, binding_cookie())
        .body(Body::empty())
        .unwrap();

    send(&app, request).await;

    let session = app.rig.sessions.sessions.lock().unwrap()[0].clone();
    assert_eq!(session.ip_address, "0.0.0.0");
}

#[tokio::test]
async fn the_last_value_of_a_repeated_parameter_wins() {
    let app = app(github(true));
    let uri = format!("/auth/social/github/callback?code=old&code={CODE}&state={STATE}");

    let (response, _) = send(&app, get(&uri, Some(&binding_cookie()))).await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        app.rig.provider.exchanged.lock().unwrap()[0].0,
        CODE.to_owned()
    );
}
