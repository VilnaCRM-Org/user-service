//! `GET /api/users/{id}` over the assembled router, with the representation the `Accept` header
//! asks for and the registration input of GraphQL read from a value.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use clap::Parser as _;
use health_check_domain::Dependency;
use service::bootstrap::AvatarPorts;
use service::bootstrap::sign_in::SignInPorts;
use service::bootstrap::social::SocialPorts;
use service::bootstrap::two_factor::TwoFactorPorts;
use service::bootstrap::{Adapters, event_bus, router};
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
use test_support::sessions::InMemorySessions;
use test_support::users::{InMemoryUsers, record};
use tower::ServiceExt as _;
use user_domain::access_token::AccessTokenIssuer as _;
use user_domain::session::{ClientContext, Session};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::crypto::Argon2PasswordHasher;
use user_infrastructure::jwt::{JwtIssuer, JwtSettings, JwtVerifier};

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";

fn config() -> Config {
    let Command::Serve(mut args) =
        Cli::parse_from(["service", "serve", "--app-env", "dev"]).command
    else {
        panic!("`serve` arguments expected");
    };
    args.database.url = Some("postgres://app:unused@127.0.0.1:1/app".to_owned());
    Config::from_args(args).unwrap()
}

fn settings() -> JwtSettings {
    JwtSettings {
        issuer: "vilnacrm-user-service".to_owned(),
        audience: "vilnacrm-api".to_owned(),
        ttl: Duration::from_mins(15),
    }
}

fn clock() -> Arc<dyn Clock> {
    Arc::new(FakeClock::at(
        SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_hours(500_000))
            .unwrap(),
    ))
}

/// The session that the token of [`read_with`] names.
fn session() -> Session {
    let start = SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_hours(500_000))
        .unwrap();
    Session::open(
        "session-1".to_owned(),
        OWNER.to_owned(),
        ClientContext {
            ip_address: "203.0.113.9".to_owned(),
            user_agent: "agent".to_owned(),
        },
        (start, start.checked_add(Duration::from_hours(1)).unwrap()),
        false,
    )
}

fn adapters() -> Adapters {
    let ids = Arc::new(SequenceUuidGenerator::starting_at(1));
    let users = Arc::new(InMemoryUsers::new().with(record(OWNER, "owner@example.com")));
    let ports_clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    let store = Arc::new(FakeKeyValueStore::new(Arc::<FakeClock>::clone(
        &ports_clock,
    )));
    Adapters {
        probes: vec![Arc::new(StubProbe::healthy(Dependency::Database))],
        event_bus: event_bus(),
        clock: clock(),
        uuid_generator: Arc::<SequenceUuidGenerator>::clone(&ids),
        metrics: Arc::new(PrometheusMetrics::new()),
        audit: Arc::new(NoAudit),
        access_tokens: Arc::new(JwtIssuer::new(JWT_PRIVATE_PEM, settings(), clock(), ids).unwrap()),
        verifier: Arc::new(JwtVerifier::new(JWT_PUBLIC_PEM, settings(), clock()).unwrap()),
        rate_limits: None,
        users: Arc::<InMemoryUsers>::clone(&users),
        pool: connect_lazy(&config().database).unwrap(),
        registrations: Arc::new(InMemoryRegistrations::new()),
        hasher: Arc::new(Argon2PasswordHasher::with_params(8, 1, 1)),
        sign_in: SignInPorts::new(
            connect_lazy(&config().database).unwrap(),
            Arc::<FakeKeyValueStore>::clone(&store),
            &config(),
        )
        .with_sessions(Arc::new(InMemorySessions::default().with(session()))),
        account_remover: Arc::new(FakeAccountRemover::new(users)),
        confirmations: Arc::new(InMemoryConfirmations::new()),
        social: SocialPorts::new(
            connect_lazy(&config().database).unwrap(),
            Arc::<FakeKeyValueStore>::clone(&store),
            &config(),
        )
        .unwrap(),
        two_factor: TwoFactorPorts::over_pool(
            connect_lazy(&config().database).unwrap(),
            store,
            &config(),
        )
        .unwrap(),
        avatars: AvatarPorts::unconnected(&config(), Arc::new(FakeObjectStore::new())),
        user_cache: CachedUserRepository::new(
            Arc::new(InMemoryUsers::new()),
            Arc::new(FakeKeyValueStore::new(Arc::<FakeClock>::clone(
                &ports_clock,
            ))),
        ),
    }
}

async fn read_with(accept: &str) -> (StatusCode, Option<String>) {
    let ids = Arc::new(SequenceUuidGenerator::starting_at(1));
    let token = JwtIssuer::new(JWT_PRIVATE_PEM, settings(), clock(), ids)
        .unwrap()
        .issue(OWNER, "session-1")
        .unwrap();
    let request = Request::get(format!("/api/users/{OWNER}"))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::ACCEPT, accept)
        .body(Body::empty())
        .unwrap();

    let response = router(adapters(), &config())
        .unwrap()
        .oneshot(request)
        .await
        .unwrap();

    let kind = response
        .headers()
        .get(header::CONTENT_TYPE)
        .map(|value| value.to_str().unwrap().to_owned());
    (response.status(), kind)
}

#[tokio::test]
async fn the_accept_header_picks_the_representation() {
    let json_ld = read_with("application/ld+json").await;
    let weighted = read_with("text/html;q=x, application/ld+json;q=0.5, */json;q=0.9; foo=1").await;
    let refused = read_with("text/html").await;
    let any_json = read_with("*/json").await;

    assert_eq!(
        json_ld,
        (
            StatusCode::OK,
            Some("application/ld+json; charset=utf-8".to_owned())
        )
    );
    assert_eq!(weighted.0, StatusCode::OK);
    assert_eq!(refused.0, StatusCode::NOT_ACCEPTABLE);
    assert_eq!(any_json.0, StatusCode::OK);
}
