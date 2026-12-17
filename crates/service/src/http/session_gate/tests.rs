use std::time::{Duration, SystemTime};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use test_support::clock::FakeClock;
use test_support::sessions::InMemorySessions;
use tower::ServiceExt as _;
use user_domain::access_token::{Principal, ROLE_SERVICE, ROLE_USER};
use user_domain::session::{ClientContext, RevocationReason, Session};

use super::*;

const NOW: u64 = 1_000;

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .unwrap()
}

fn session(id: &str) -> Session {
    Session::open(
        id.to_owned(),
        "user-1".to_owned(),
        ClientContext {
            ip_address: "203.0.113.9".to_owned(),
            user_agent: "agent".to_owned(),
        },
        (at(0), at(2_000)),
        false,
    )
}

fn user(session_id: Option<&str>) -> Principal {
    Principal::new(
        "user-1".to_owned(),
        session_id.map(str::to_owned),
        vec![ROLE_USER.to_owned()],
    )
}

async fn reached() -> &'static str {
    "reached"
}

async fn status(sessions: InMemorySessions, principal: Option<Principal>) -> StatusCode {
    let gate = SessionGate::new(Arc::new(sessions), Arc::new(FakeClock::at(at(NOW))));
    let app = Router::new()
        .fallback(reached)
        .layer(axum::middleware::from_fn_with_state(
            gate,
            require_active_session,
        ));
    let mut request = Request::builder().uri("/").body(Body::empty()).unwrap();
    if let Some(principal) = principal {
        request.extensions_mut().insert(principal);
    }
    app.oneshot(request).await.unwrap().status()
}

#[tokio::test]
async fn a_user_on_an_active_session_is_let_through() {
    let sessions = InMemorySessions::default().with(session("s1"));

    assert_eq!(
        status(sessions, Some(user(Some("s1")))).await,
        StatusCode::OK
    );
}

#[tokio::test]
async fn a_request_without_a_principal_is_let_through() {
    assert_eq!(
        status(InMemorySessions::default(), None).await,
        StatusCode::OK
    );
}

#[tokio::test]
async fn a_service_token_needs_no_session() {
    let service = Principal::new(
        "client".to_owned(),
        Some("token-id".to_owned()),
        vec![ROLE_SERVICE.to_owned()],
    );

    assert_eq!(
        status(InMemorySessions::default(), Some(service)).await,
        StatusCode::OK
    );
}

#[tokio::test]
async fn a_revoked_session_refuses_a_token_that_has_not_expired() {
    let mut revoked = session("s1");
    revoked.revoke(at(500), RevocationReason::Logout);
    let sessions = InMemorySessions::default().with(revoked);

    assert_eq!(
        status(sessions, Some(user(Some("s1")))).await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn an_expired_session_refuses_the_token() {
    let mut expired = session("s1");
    expired.expires_at = at(NOW - 1);
    let sessions = InMemorySessions::default().with(expired);

    assert_eq!(
        status(sessions, Some(user(Some("s1")))).await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_session_that_does_not_exist_refuses_the_token() {
    assert_eq!(
        status(InMemorySessions::default(), Some(user(Some("gone")))).await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_user_token_without_a_session_is_refused() {
    assert_eq!(
        status(InMemorySessions::default(), Some(user(None))).await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_store_that_fails_refuses_the_request_with_503() {
    let sessions = InMemorySessions::default().failing();

    assert_eq!(
        status(sessions, Some(user(Some("s1")))).await,
        StatusCode::SERVICE_UNAVAILABLE
    );
}
