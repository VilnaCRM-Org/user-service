use std::time::{Duration, SystemTime};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use test_support::clock::FakeClock;
use test_support::sessions::InMemorySessions;
use test_support::users::{InMemoryUsers, record};
use tower::ServiceExt as _;
use user_domain::access_token::{Principal, ROLE_SERVICE, ROLE_USER};
use user_domain::session::{ClientContext, RevocationReason, Session};

use super::*;
use crate::service_tokens::ServiceTokensUnavailable;

/// Judges every service token the same way, or fails.
#[derive(Debug, Clone, Copy)]
struct Tokens(Result<bool, ServiceTokensUnavailable>);

#[async_trait::async_trait]
impl ServiceTokens for Tokens {
    async fn is_usable(&self, _id: &str, _client: &str) -> Result<bool, ServiceTokensUnavailable> {
        self.0
    }
}

const NOW: u64 = 1_000;
const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .unwrap()
}

fn session(id: &str) -> Session {
    Session::open(
        id.to_owned(),
        OWNER.to_owned(),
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
        OWNER.to_owned(),
        session_id.map(str::to_owned),
        vec![ROLE_USER.to_owned()],
    )
}

async fn reached() -> &'static str {
    "reached"
}

fn accounts() -> InMemoryUsers {
    InMemoryUsers::new().with(record(OWNER, "owner@example.com"))
}

async fn status(sessions: InMemorySessions, principal: Option<Principal>) -> StatusCode {
    status_with(sessions, accounts(), principal).await
}

async fn status_with(
    sessions: InMemorySessions,
    users: InMemoryUsers,
    principal: Option<Principal>,
) -> StatusCode {
    status_over(sessions, users, Tokens(Ok(true)), principal).await
}

async fn status_over(
    sessions: InMemorySessions,
    users: InMemoryUsers,
    tokens: Tokens,
    principal: Option<Principal>,
) -> StatusCode {
    let gate = SessionGate::new(
        Arc::new(sessions),
        Arc::new(users),
        Arc::new(tokens),
        Arc::new(FakeClock::at(at(NOW))),
    );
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
async fn a_usable_service_token_needs_no_session() {
    assert_eq!(service_status(Tokens(Ok(true))).await, StatusCode::OK);
}

fn service() -> Principal {
    Principal::new(
        "client".to_owned(),
        Some("token-id".to_owned()),
        vec![ROLE_SERVICE.to_owned()],
    )
}

async fn service_status(tokens: Tokens) -> StatusCode {
    status_over(
        InMemorySessions::default(),
        InMemoryUsers::new(),
        tokens,
        Some(service()),
    )
    .await
}

#[tokio::test]
async fn a_revoked_unknown_or_deactivated_service_token_is_refused() {
    assert_eq!(
        service_status(Tokens(Ok(false))).await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_service_token_store_that_fails_refuses_the_request_with_503() {
    assert_eq!(
        service_status(Tokens(Err(ServiceTokensUnavailable))).await,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test]
async fn a_session_of_another_user_refuses_the_token() {
    let sessions = InMemorySessions::default().with(session("s1"));
    let users = InMemoryUsers::new().with(record(
        "a7a7a7a7-9840-4235-a6da-39b8debfb220",
        "x@example.com",
    ));
    let stranger = Principal::new(
        "a7a7a7a7-9840-4235-a6da-39b8debfb220".to_owned(),
        Some("s1".to_owned()),
        vec![ROLE_USER.to_owned()],
    );

    assert_eq!(
        status_with(sessions, users, Some(stranger)).await,
        StatusCode::UNAUTHORIZED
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

#[tokio::test]
async fn a_token_whose_account_is_gone_is_refused() {
    let sessions = InMemorySessions::default().with(session("s1"));

    assert_eq!(
        status_with(sessions, InMemoryUsers::new(), Some(user(Some("s1")))).await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_subject_that_is_an_address_names_the_account_by_address() {
    let address = |subject: &str| {
        Principal::new(
            subject.to_owned(),
            Some("s1".to_owned()),
            vec![ROLE_USER.to_owned()],
        )
    };
    let sessions = || InMemorySessions::default().with(session("s1"));

    assert_eq!(
        status(sessions(), Some(address("owner@example.com"))).await,
        StatusCode::OK
    );
    assert_eq!(
        status(sessions(), Some(address("other@example.com"))).await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_user_store_that_fails_refuses_the_request_with_503() {
    let sessions = InMemorySessions::default().with(session("s1"));

    assert_eq!(
        status_with(sessions, InMemoryUsers::failing(), Some(user(Some("s1")))).await,
        StatusCode::SERVICE_UNAVAILABLE
    );
}
