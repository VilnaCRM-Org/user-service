//! The web process opens one PostgreSQL pool and every feature reads and writes through it.
//!
//! The pool of the process is exhausted on purpose: a test holds every connection of it. A route
//! whose adapters were built over a pool of their own would still find a connection there and
//! answer; over the shared pool it can only wait for `DATABASE_ACQUIRE_TIMEOUT` and fail. Once the
//! connections are given back, the same requests succeed, which proves that the failures came from
//! the pool and from nothing else.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, header};
use serde_json::{Value, json};
use service::bootstrap::{Adapters, router};
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use test_support::clock::FakeClock;
use test_support::kv::FakeKeyValueStore;
use tower::ServiceExt as _;
use user_infrastructure::persistence::users::PgUserRepository;

use crate::in_process::base_config;
use crate::support::database_url;

/// The connections the pool of the process may open.
const MAX_CONNECTIONS: u32 = 2;

/// Basic credentials of a client that does not exist: the token endpoint still has to ask the
/// database for it.
const CLIENT: &str = "Basic dW5rbm93bjpzZWNyZXQ=";

/// The requests of the features that reach the database first, one per adapter family: the users
/// and the sign-in, the reset tokens, the passkey challenges, the OAuth clients, the registrations.
fn requests() -> Vec<(&'static str, Value)> {
    vec![
        (
            "/api/signin",
            json!({ "email": "pool@single.example", "password": "passWORD1" }),
        ),
        (
            "/api/reset-password",
            json!({ "email": "pool@single.example" }),
        ),
        (
            "/api/reset-password/confirm",
            json!({ "token": "a".repeat(32), "newPassword": "passWORD1" }),
        ),
        (
            "/api/passkeys/signin/options",
            json!({ "email": "pool@single.example" }),
        ),
        (
            "/api/passkeys/signup/options",
            json!({ "email": "passkey@single.example", "initials": "PK" }),
        ),
        (
            "/api/users",
            json!({ "email": "new@single.example", "initials": "NW", "password": "passWORD1" }),
        ),
        (
            "/api/oauth/token",
            json!({ "grant_type": "client_credentials" }),
        ),
    ]
}

async fn status(app: &Router, path: &str, body: &Value) -> u16 {
    let mut request = Request::builder()
        .method("POST")
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, CLIENT)
        .body(Body::from(body.to_string()))
        .expect("a valid request");
    request.extensions_mut().insert(ConnectInfo(SocketAddr::new(
        IpAddr::V4(Ipv4Addr::new(203, 0, 113, 9)),
        54_321,
    )));
    app.clone()
        .oneshot(request)
        .await
        .expect("infallible")
        .status()
        .as_u16()
}

async fn statuses(app: &Router) -> Vec<(&'static str, u16)> {
    let mut answers = Vec::new();
    for (path, body) in requests() {
        answers.push((path, status(app, path, &body).await));
    }
    answers
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_exhausted_pool_leaves_no_feature_a_connection_of_its_own(pool: PgPool) {
    let mut config = base_config(&database_url(&pool).await);
    config.database.max_connections = MAX_CONNECTIONS;
    config.database.acquire_timeout = Duration::from_millis(300);
    let clock = Arc::new(FakeClock::at(std::time::SystemTime::UNIX_EPOCH));
    let mut adapters = Adapters::connect(&config)
        .expect("production wiring")
        .with_lockout_store(&config, Arc::new(FakeKeyValueStore::new(clock)));
    adapters.rate_limits = None;
    adapters.users = Arc::new(PgUserRepository::new(adapters.pool.clone()));
    let shared = adapters.pool.clone();
    let app = router(adapters, &config).expect("assembled router");
    let mut held = Vec::new();
    for _ in 0..MAX_CONNECTIONS {
        held.push(
            shared
                .acquire()
                .await
                .expect("a connection of the process pool"),
        );
    }

    let exhausted = statuses(&app).await;
    drop(held);
    let released = statuses(&app).await;

    for ((path, exhausted), (_, released)) in exhausted.iter().zip(&released) {
        assert!(
            *exhausted >= 500,
            "{path} answered {exhausted} with the pool exhausted"
        );
        assert!(
            *released < 500,
            "{path} answered {released} once the pool was free"
        );
    }
    assert_eq!(
        shared.size(),
        MAX_CONNECTIONS,
        "the one pool is the only one that opened"
    );
}
