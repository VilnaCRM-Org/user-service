//! The cap on the password checks of one client at once, through the assembled router.
//!
//! Each test runs on a runtime with one blocking thread and keeps it busy, so that a password hash
//! that was admitted cannot end: which requests overlap is decided by the test, not by timing.

use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, mpsc};
use std::task::Poll;
use std::time::{Duration, SystemTime};

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, Response, StatusCode, header};
use clap::Parser as _;
use health_check_domain::Dependency;
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use service::bootstrap::sign_in::SignInPorts;
use service::bootstrap::social::SocialPorts;
use service::bootstrap::two_factor::TwoFactorPorts;
use service::bootstrap::{Adapters, AvatarPorts, event_bus, router};
use service::cli::{Cli, Command};
use service::config::Config;
use shared_domain::{Clock, NoAudit};
use shared_infrastructure::persistence::connect_lazy;
use shared_infrastructure::telemetry::PrometheusMetrics;
use test_support::account_removal::FakeAccountRemover;
use test_support::clock::FakeClock;
use test_support::confirmations::InMemoryConfirmations;
use test_support::id::SequenceUuidGenerator;
use test_support::keys::{JWT_PRIVATE_PEM, JWT_PUBLIC_PEM};
use test_support::kv::FakeKeyValueStore;
use test_support::object_store::FakeObjectStore;
use test_support::probe::StubProbe;
use test_support::registrations::InMemoryRegistrations;
use test_support::users::InMemoryUsers;
use tower::ServiceExt as _;
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::crypto::Argon2PasswordHasher;
use user_infrastructure::jwt::{JwtIssuer, JwtSettings, JwtVerifier};

const ONE: &str = "203.0.113.7";
const OTHER: &str = "203.0.113.8";
/// An address of the trusted network of the tests: the gateway itself.
const GATEWAY: &str = "10.0.0.1";

fn config() -> Config {
    let Command::Serve(mut args) = Cli::parse_from([
        "service",
        "serve",
        "--app-env",
        "dev",
        "--password-hash-max-per-client",
        "1",
        "--password-legacy-timing-floor-ms",
        "0",
        "--gateway-trusted-cidrs",
        "10.0.0.0/8",
    ])
    .command
    else {
        panic!("`serve` arguments expected");
    };
    args.database.url = Some("postgres://app:unused@127.0.0.1:1/app".to_owned());
    Config::from_args(args).unwrap()
}

/// The service over in-memory stores; nothing connects to anything.
fn app() -> Router {
    let config = config();
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(
        SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_hours(500_000))
            .unwrap(),
    ));
    let ids = Arc::new(SequenceUuidGenerator::starting_at(1));
    let jwt = || JwtSettings {
        issuer: "vilnacrm-user-service".to_owned(),
        audience: "vilnacrm-api".to_owned(),
        ttl: Duration::from_mins(15),
    };
    let store = || {
        Arc::new(FakeKeyValueStore::new(Arc::new(FakeClock::at(
            SystemTime::UNIX_EPOCH,
        ))))
    };
    let pool = || connect_lazy(&config.database).unwrap();
    let users = Arc::new(InMemoryUsers::new());
    let adapters = Adapters {
        probes: vec![Arc::new(StubProbe::healthy(Dependency::Database))],
        event_bus: event_bus(),
        clock: Arc::clone(&clock),
        uuid_generator: Arc::<SequenceUuidGenerator>::clone(&ids),
        metrics: Arc::new(PrometheusMetrics::new()),
        audit: Arc::new(NoAudit),
        access_tokens: Arc::new(
            JwtIssuer::new(JWT_PRIVATE_PEM, jwt(), Arc::clone(&clock), ids).unwrap(),
        ),
        verifier: Arc::new(JwtVerifier::new(JWT_PUBLIC_PEM, jwt(), clock).unwrap()),
        rate_limits: None,
        users: Arc::<InMemoryUsers>::clone(&users),
        registrations: Arc::new(InMemoryRegistrations::new()),
        confirmations: Arc::new(InMemoryConfirmations::new()),
        hasher: Arc::new(Argon2PasswordHasher::with_params(8, 1, 1)),
        sign_in: SignInPorts::new(pool(), store(), &config),
        two_factor: TwoFactorPorts::over_pool(pool(), store(), &config).unwrap(),
        avatars: AvatarPorts::unconnected(&config, Arc::new(FakeObjectStore::new())),
        social: SocialPorts::new(pool(), store(), &config).unwrap(),
        pool: pool(),
        account_remover: Arc::new(FakeAccountRemover::new(Arc::clone(&users))),
        user_cache: CachedUserRepository::new(users, store()),
    };
    router(adapters, &config).unwrap()
}

fn post(peer: &str, path: &str, body: &Value) -> Request<Body> {
    Request::post(path)
        .extension(ConnectInfo(SocketAddr::new(peer.parse().unwrap(), 4000)))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn sign_in(peer: &str) -> Request<Body> {
    let body = json!({ "email": "nobody@example.com", "password": "Passw0rd!" });
    post(peer, "/api/signin", &body)
}

type Running = Pin<Box<dyn Future<Output = Response<Body>> + Send>>;

/// Sends the request and runs it until it waits, which here is for its password hash.
async fn begun(app: &Router, request: Request<Body>) -> Running {
    let app = app.clone();
    let mut running: Running = Box::pin(async move { app.oneshot(request).await.unwrap() });
    std::future::poll_fn(|context| {
        assert!(running.as_mut().poll(context).is_pending(), "not held back");
        Poll::Ready(())
    })
    .await;
    running
}

/// The one blocking thread of the runtime, kept busy until it is released.
struct Blocked {
    release: mpsc::Sender<()>,
    thread: tokio::task::JoinHandle<()>,
}

impl Blocked {
    fn new() -> Self {
        let (release, blocked) = mpsc::channel();
        let thread = tokio::task::spawn_blocking(move || blocked.recv().unwrap());
        Self { release, thread }
    }

    /// Frees the thread and waits until it has run everything that was queued behind it.
    async fn released(self) {
        self.release.send(()).unwrap();
        self.thread.await.unwrap();
        tokio::task::spawn_blocking(|| ()).await.unwrap();
    }
}

fn run<F: Future>(test: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap()
        .block_on(test)
}

fn assert_refused(answer: &Response<Body>) {
    assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(answer.headers()[header::RETRY_AFTER], "1");
}

#[test]
fn the_password_checks_of_one_client_are_capped() {
    run(async {
        let app = app();
        let blocked = Blocked::new();

        let first = begun(&app, sign_in(ONE)).await;
        let refused = app.clone().oneshot(sign_in(ONE)).await.unwrap();
        let other = begun(&app, sign_in(OTHER)).await;
        blocked.released().await;

        assert_refused(&refused);
        assert_eq!(first.await.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(other.await.status(), StatusCode::UNAUTHORIZED);
    });
}

#[test]
fn a_place_is_free_once_the_hash_ends_although_the_request_is_not_answered() {
    run(async {
        let app = app();
        let blocked = Blocked::new();
        let unanswered = begun(&app, sign_in(ONE)).await;
        blocked.released().await;

        let next = app.clone().oneshot(sign_in(ONE)).await.unwrap();

        assert_eq!(next.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(unanswered.await.status(), StatusCode::UNAUTHORIZED);
    });
}

#[test]
fn requests_of_the_gateway_itself_are_not_capped() {
    run(async {
        let app = app();
        let blocked = Blocked::new();

        let first = begun(&app, sign_in(GATEWAY)).await;
        let second = begun(&app, sign_in(GATEWAY)).await;
        blocked.released().await;

        assert_eq!(first.await.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(second.await.status(), StatusCode::UNAUTHORIZED);
    });
}

#[test]
fn a_gateway_that_is_not_trusted_does_not_make_all_clients_share_the_cap() {
    run(async {
        let app = app();
        let blocked = Blocked::new();
        let forwarded = || {
            let mut request = sign_in("192.0.2.1");
            request
                .headers_mut()
                .insert("x-forwarded-for", ONE.parse().unwrap());
            request
        };

        let first = begun(&app, forwarded()).await;
        let second = begun(&app, forwarded()).await;
        blocked.released().await;

        assert_eq!(first.await.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(second.await.status(), StatusCode::UNAUTHORIZED);
    });
}

#[test]
fn a_write_over_the_cap_is_refused_as_unavailable() {
    run(async {
        let app = app();
        let registration = |email: &str| {
            let body = json!({ "email": email, "initials": "AB", "password": "Passw0rd1!" });
            post(ONE, "/api/users", &body)
        };
        let blocked = Blocked::new();

        let first = begun(&app, registration("first@example.com")).await;
        let refused = app
            .clone()
            .oneshot(registration("second@example.com"))
            .await
            .unwrap();
        blocked.released().await;

        assert_refused(&refused);
        assert_eq!(first.await.status(), StatusCode::CREATED);
    });
}

#[test]
fn a_graphql_sign_in_over_the_cap_is_answered_as_unavailable() {
    run(async {
        let app = app();
        let mutation = json!({ "query": "mutation { signInUser(input: {
            email: \"nobody@example.com\", password: \"Passw0rd!\"
        }) { clientMutationId } }" });
        let blocked = Blocked::new();

        let first = begun(&app, sign_in(ONE)).await;
        let refused = app
            .clone()
            .oneshot(post(ONE, "/api/graphql", &mutation))
            .await
            .unwrap();
        blocked.released().await;

        let body = refused.into_body().collect().await.unwrap().to_bytes();
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["errors"][0]["extensions"]["status"], 503, "{body}");
        assert_eq!(first.await.status(), StatusCode::UNAUTHORIZED);
    });
}
