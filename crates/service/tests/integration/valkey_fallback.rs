//! Valkey stops, hangs and comes back while the service runs: the database stands in for it.
//!
//! The service is the production wiring, and only the way to Valkey is a test double: a proxy in
//! front of the Valkey of the compose stack that can refuse, keep silent and forward again. One
//! router answers every request of a test, as one process does, so the breaker is one too.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, header};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use service::bootstrap::{Adapters, AvatarPorts, router};
use service::config::Config;
use service::config::read::RateLimit;
use shared_domain::UuidGenerator as _;
use shared_infrastructure::id::UuidV7Generator;
use shared_infrastructure::persistence::MIGRATOR;
use shared_infrastructure::telemetry::PrometheusMetrics;
use sqlx::PgPool;
use test_support::object_store::FakeObjectStore;
use tokio::io::copy_bidirectional;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::time::Instant;
use tower::ServiceExt as _;
use user_domain::credential::{PasswordHasher as _, SecretCipher as _};
use user_domain::user::normalize_email;
use user_infrastructure::crypto::{AesGcmSecretCipher, Argon2PasswordHasher};

use crate::in_process::{Reply, TWO_FACTOR_KEY, base_config};
use crate::support::{database_url, from_environment};

static PASSWORD: LazyLock<String> = LazyLock::new(fresh_password);
static WRONG_PASSWORD: LazyLock<String> = LazyLock::new(fresh_password);

/// A password of this run: capital letters and digits.
fn fresh_password() -> String {
    let [first, second] = [(); 2].map(|()| UuidV7Generator.generate().to_string());
    let (_, end) = second.split_at_checked(24).unwrap();
    format!("{first}{end}").to_uppercase()
}

const STORE_FAILURES: &str = "user_service_rate_limit_store_failures_total";
const TOTP_SECRET: &str = "JBSWY3DPEHPK3PXP";
/// The failures that lock an account, and its second factor, in these tests.
const LIMIT: u32 = 3;
/// Longer than the breaker stays open.
const PAUSE: Duration = Duration::from_millis(5_200);

/// How the proxy treats its connections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Open,
    Stopped,
    Hanging,
}

/// The proxy in front of Valkey.
#[derive(Debug)]
struct Proxy {
    address: SocketAddr,
    way: watch::Sender<Way>,
}

impl Proxy {
    #[expect(
        clippy::disallowed_methods,
        reason = "the proxy of the test owns its sockets"
    )]
    async fn start(target: String) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (way, state) = watch::channel(Way::Open);
        tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                tokio::spawn(forward(client, target.clone(), state.clone()));
            }
        });
        Self { address, way }
    }

    fn turn(&self, way: Way) {
        self.way.send_replace(way);
    }
}

/// Serves one connection until the way changes, which ends it.
#[expect(
    clippy::disallowed_methods,
    reason = "the proxy of the test owns its sockets"
)]
async fn forward(mut client: TcpStream, target: String, mut state: watch::Receiver<Way>) {
    let way = *state.borrow_and_update();
    let served = async {
        match way {
            Way::Open => {
                let mut valkey = TcpStream::connect(target).await.unwrap();
                drop(copy_bidirectional(&mut client, &mut valkey).await);
            }
            Way::Stopped => {}
            Way::Hanging => std::future::pending().await,
        }
    };
    tokio::select! {
        () = served => {}
        _ = state.changed() => {}
    }
}

/// The running service, its registry and the way to Valkey.
#[derive(Debug)]
struct Running {
    app: Router,
    metrics: Arc<PrometheusMetrics>,
    proxy: Proxy,
    peer: IpAddr,
    pool: PgPool,
}

impl Running {
    async fn start(pool: PgPool, adjust: impl FnOnce(&mut Config) + Send) -> Self {
        let url = from_environment("VALKEY_URL")
            .expect("VALKEY_URL is not set; run the tests through `make`")
            .into_string()
            .unwrap();
        let (scheme, rest) = url.split_once("://").unwrap();
        let (authority, database) = rest.rsplit_once('/').unwrap_or((rest, "0"));
        let (login, target) = authority
            .rsplit_once('@')
            .map_or((String::new(), authority), |(login, target)| {
                (format!("{login}@"), target)
            });
        let proxy = Proxy::start(target.to_owned()).await;
        let mut config = base_config(&database_url(&pool).await);
        config.valkey.url = format!("{scheme}://{login}{}/{database}", proxy.address);
        config.valkey.connect_timeout = Duration::from_millis(400);
        config.valkey.command_timeout = Duration::from_millis(200);
        config.auth.lockout_max_attempts = LIMIT;
        config.auth.two_factor_lockout_max_attempts = LIMIT;
        adjust(&mut config);
        let mut adapters = Adapters::connect(&config).expect("production wiring");
        adapters.avatars = AvatarPorts::unconnected(&config, Arc::new(FakeObjectStore::new()));
        let metrics = Arc::clone(&adapters.metrics);
        let app = router(adapters, &config).expect("assembled router");
        // Buckets live in the shared Valkey, so every test is a client of its own.
        let id = UuidV7Generator.generate().to_string();
        let (_, digits) = id.split_at_checked(30).unwrap();
        let random = u32::from_str_radix(digits, 16).unwrap();
        let [_, second, third, fourth] = random.to_be_bytes();
        Self {
            app,
            metrics,
            proxy,
            peer: IpAddr::V4(Ipv4Addr::new(100, second, third, fourth)),
            pool,
        }
    }

    async fn call(&self, method: &str, path: &str, body: Value) -> Reply {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .expect("a valid request");
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(self.peer, 54_321)));
        let response = self.app.clone().oneshot(request).await.expect("infallible");
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        Reply {
            status,
            headers,
            body: String::from_utf8_lossy(&bytes).into_owned(),
        }
    }

    async fn sign_in(&self, email: &str, password: &str) -> Reply {
        let body = json!({ "email": email, "password": password });
        self.call("POST", "/api/signin", body).await
    }

    async fn health(&self) -> u16 {
        self.call("GET", "/api/health", Value::Null).await.status
    }

    fn sample(&self, series: &str) -> f64 {
        let start = format!("{series} ");
        self.metrics
            .render()
            .lines()
            .find_map(|line| line.strip_prefix(&start).map(str::to_owned))
            .unwrap_or_else(|| panic!("{series} is not exported"))
            .parse()
            .unwrap()
    }

    /// Whether the breaker is open, as Prometheus sees it.
    fn is_open(&self) -> bool {
        self.sample("user_service_valkey_breaker_open") > 0.5
    }

    async fn seed(&self, second_factor: bool) -> String {
        let id = UuidV7Generator.generate().to_string();
        let email = format!("{id}@fallback.example");
        let hash = Argon2PasswordHasher::with_params(8, 1, 1)
            .hash(&PASSWORD)
            .await
            .unwrap();
        let sealed = AesGcmSecretCipher::new("v1", TWO_FACTOR_KEY)
            .unwrap()
            .encrypt(TOTP_SECRET)
            .unwrap();
        sqlx::query(
            "INSERT INTO users (id, email, normalized_email, initials, password, confirmed, \
             has_password, two_factor_enabled, two_factor_secret) \
             VALUES ($1::uuid, $2, $3, 'TU', $4, true, true, $5, CASE WHEN $5 THEN $6 END)",
        )
        .bind(&id)
        .bind(&email)
        .bind(normalize_email(&email))
        .bind(hash)
        .bind(second_factor)
        .bind(sealed)
        .execute(&self.pool)
        .await
        .unwrap();
        email
    }
}

/// Signs up, signs in, locks at the limit and keeps the lock; every answer is that of a service
/// with a Valkey.
async fn serves_without_valkey(way: Way, pool: PgPool) {
    let service = Running::start(pool, |_| {}).await;
    let email = service.seed(false).await;
    let locked = service.seed(false).await;
    assert_eq!(service.health().await, 204);
    service.proxy.turn(way);

    let new = format!("{}@fallback.example", UuidV7Generator.generate());
    let sign_up = json!({ "email": new, "initials": "NW", "password": "passWORD1" });
    let sign_up = service.call("POST", "/api/users", sign_up).await;
    assert_eq!(sign_up.status, 201, "{}", sign_up.body);
    assert_eq!(service.sign_in(&email, &PASSWORD).await.status, 200);
    assert_eq!(service.health().await, 204);
    for attempt in 1..LIMIT {
        let reply = service.sign_in(&locked, &WRONG_PASSWORD).await;
        assert_eq!(reply.status, 401, "failure {attempt}: {}", reply.body);
    }
    assert_eq!(service.sign_in(&locked, &WRONG_PASSWORD).await.status, 423);
    assert_eq!(service.sign_in(&locked, &PASSWORD).await.status, 423);

    assert!(service.is_open());
    let quick = Instant::now();
    assert_eq!(service.sign_in(&email, &PASSWORD).await.status, 200);
    assert!(quick.elapsed() < Duration::from_secs(1));
    for purpose in ["rate_limit", "lockout"] {
        let series =
            format!("user_service_store_fallback_total{{use=\"{purpose}\",outcome=\"served\"}}");
        assert!(service.sample(&series) > 0.0, "{purpose}");
    }

    service.proxy.turn(Way::Open);
    tokio::time::sleep(PAUSE).await;
    assert_eq!(service.sign_in(&email, &PASSWORD).await.status, 200);
    assert!(!service.is_open());
    let reply = service.sign_in(&locked, &PASSWORD).await;
    assert_eq!(reply.status, 423, "the lock outlives the outage");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_stopped_valkey_costs_no_request(pool: PgPool) {
    serves_without_valkey(Way::Stopped, pool).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_hanging_valkey_costs_no_request(pool: PgPool) {
    serves_without_valkey(Way::Hanging, pool).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn without_valkey_a_client_gets_429_at_its_limit(pool: PgPool) {
    let service = Running::start(pool, |config| {
        for limiter in &mut config.rate_limits.0 {
            if limiter.name == "signin_ip" {
                limiter.limit = RateLimit {
                    max_requests: 2,
                    interval: Duration::from_hours(1),
                };
            }
        }
    })
    .await;
    let email = service.seed(false).await;
    service.proxy.turn(Way::Stopped);

    for _ in 0..2 {
        assert_eq!(service.sign_in(&email, &PASSWORD).await.status, 200);
    }
    let refused = service.sign_in(&email, &PASSWORD).await;

    assert_eq!(refused.status, 429, "{}", refused.body);
    assert!(refused.headers.contains_key("retry-after"));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn without_valkey_the_second_factor_is_checked_and_locks_at_its_limit(pool: PgPool) {
    let service = Running::start(pool, |_| {}).await;
    let email = service.seed(true).await;
    service.proxy.turn(Way::Stopped);
    let signed_in = service.sign_in(&email, &PASSWORD).await;
    assert_eq!(signed_in.status, 200, "{}", signed_in.body);
    let pending = signed_in.json()["pending_session_id"].clone();

    let mut answers = Vec::new();
    for _ in 0..=LIMIT {
        let body = json!({ "pendingSessionId": pending, "twoFactorCode": "000000" });
        answers.push(service.call("POST", "/api/signin/2fa", body).await.status);
    }

    assert!(
        answers.iter().all(|status| (400..500).contains(status)),
        "{answers:?}"
    );
    assert_eq!(answers.last(), Some(&423), "{answers:?}");
    assert!(
        service
            .sample("user_service_store_fallback_total{use=\"second_factor\",outcome=\"served\"}")
            >= f64::from(LIMIT)
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn health_fails_when_neither_store_answers(pool: PgPool) {
    let service = Running::start(pool, |config| {
        config.database.url = "postgres://app:unused@127.0.0.1:1/app".to_owned();
        config.database.acquire_timeout = Duration::from_secs(1);
    })
    .await;
    service.proxy.turn(Way::Stopped);

    assert_eq!(service.health().await, 500);
    let refused = service.sign_in("nobody@fallback.example", &PASSWORD).await;
    assert_eq!(refused.status, 503, "{}", refused.body);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_lost_lockout_server_opens_a_breaker_that_the_main_one_does_not_close(pool: PgPool) {
    let service = Running::start(pool, |config| {
        config.valkey.lockout_url = "redis://127.0.0.1:1/0".to_owned();
    })
    .await;
    let email = service.seed(false).await;

    for _ in 1..LIMIT {
        assert_eq!(service.health().await, 204);
        assert_eq!(service.sign_in(&email, &WRONG_PASSWORD).await.status, 401);
    }

    for password in [&WRONG_PASSWORD, &PASSWORD] {
        assert_eq!(service.sign_in(&email, password).await.status, 423);
    }
    assert_eq!(service.health().await, 204);
    assert!(service.is_open());
    let limited = "user_service_store_fallback_total{use=\"rate_limit\",outcome=\"served\"}";
    assert!(
        service.sample(limited) < 0.5,
        "the main server still counts the requests"
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_locks_that_valkey_set_hold_when_it_is_lost(pool: PgPool) {
    let service = Running::start(pool, |_| {}).await;
    let email = service.seed(false).await;
    let with_factor = service.seed(true).await;
    let signed_in = service.sign_in(&with_factor, &PASSWORD).await;
    let pending = signed_in.json()["pending_session_id"].clone();
    let code = json!({ "pendingSessionId": pending, "twoFactorCode": "000000" });
    for _ in 0..LIMIT {
        service.sign_in(&email, &WRONG_PASSWORD).await;
        service.call("POST", "/api/signin/2fa", code.clone()).await;
    }
    assert!(service.sample(STORE_FAILURES) < 0.5);

    service.proxy.turn(Way::Stopped);

    assert_eq!(service.sign_in(&email, &PASSWORD).await.status, 423);
    let refused = service.call("POST", "/api/signin/2fa", code).await;
    assert_eq!(refused.status, 423, "{}", refused.body);
}

/// `canary-valkey-failures` stops a release when the counter is not 0, `canary-health` when the gauge
/// is not 0. The readiness checks of a pod are enough for both: each one asks the rate limiter, which
/// counts, and Valkey itself, which does not.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_version_that_cannot_reach_valkey_shows_in_both_canary_checks(pool: PgPool) {
    let service = Running::start(pool, |_| {}).await;
    assert_eq!(service.health().await, 204);
    assert!(service.sample(STORE_FAILURES) < 0.5);
    service.proxy.turn(Way::Stopped);

    assert_eq!(service.health().await, 204);
    let counted = service.sample(STORE_FAILURES);
    assert!((0.5..1.5).contains(&counted), "{counted}");
    for _ in 0..2 {
        assert_eq!(service.health().await, 204);
    }
    assert!(service.is_open());
}
