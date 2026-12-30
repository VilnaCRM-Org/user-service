use std::sync::Arc;
use std::time::SystemTime;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use health_check_domain::{Dependency, HealthProbe};
use http_body_util::BodyExt as _;
use serde_json::Value;
use shared_domain::{Clock, Metrics, NoAudit};
use shared_infrastructure::bus::{DuplicateHandler, InMemoryCommandBus, InMemoryQueryBus};
use shared_infrastructure::persistence::connect_lazy;
use shared_infrastructure::telemetry::PrometheusMetrics;
use test_support::account_removal::FakeAccountRemover;
use test_support::clock::FakeClock;
use test_support::confirmations::InMemoryConfirmations;
use test_support::id::SequenceUuidGenerator;
use test_support::kv::FakeKeyValueStore;
use test_support::object_store::FakeObjectStore;
use test_support::probe::StubProbe;
use test_support::registrations::InMemoryRegistrations;
use test_support::users::InMemoryUsers;
use tower::ServiceExt as _;
use user_application::query::get_user::UserReader;
use user_domain::user::AvatarKey;
use user_domain::user::UserRepository;
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::crypto::Argon2PasswordHasher;
use user_infrastructure::jwt::{UnavailableIssuer, UnavailableVerifier};

use super::{
    Adapters, BootstrapError, Stores, avatar_urls, create_user_batch_handler, create_user_handler,
    delete_user_handler, event_bus, key_files, rate_limit_state, register_commands,
    register_queries, router,
};
use crate::bootstrap::AvatarPorts;
use crate::bootstrap::sign_in::SignInPorts;
use crate::bootstrap::social::SocialPorts;
use crate::bootstrap::two_factor::TwoFactorPorts;
use crate::cli::ServeArgs;
use crate::command::serve::sampler;
use crate::config::Config;

const ALL: [Dependency; 3] = [
    Dependency::Database,
    Dependency::Cache,
    Dependency::KeyMaterial,
];

struct Answer {
    status: StatusCode,
    body: String,
}

pub(super) fn config(app_env: &str) -> Config {
    let mut args = ServeArgs {
        app_env: Some(app_env.to_owned()),
        ..ServeArgs::default()
    };
    args.database.url = Some("postgres://app:unused@127.0.0.1:1/app".to_owned());
    let mut config = Config::from_args(args).unwrap();
    config.auth.password_hash_memory_kib = 8;
    config.auth.password_hash_iterations = 1;
    config
}

fn healthy_probes() -> Vec<Arc<dyn HealthProbe>> {
    vec![
        Arc::new(StubProbe::healthy(Dependency::Database)),
        Arc::new(StubProbe::healthy(Dependency::Cache)),
        Arc::new(StubProbe::healthy(Dependency::KeyMaterial)),
    ]
}

fn sign_in_ports(config: &Config) -> SignInPorts {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    SignInPorts::new(
        connect_lazy(&config.database).unwrap(),
        Arc::new(FakeKeyValueStore::new(clock)),
        config,
    )
}

fn two_factor_ports(config: &Config) -> TwoFactorPorts {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    TwoFactorPorts::over_pool(
        connect_lazy(&config.database).unwrap(),
        Arc::new(FakeKeyValueStore::new(clock)),
        config,
    )
    .unwrap()
}

fn social_ports(config: &Config) -> SocialPorts {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    SocialPorts::new(
        connect_lazy(&config.database).unwrap(),
        Arc::new(FakeKeyValueStore::new(clock)),
        config,
    )
    .unwrap()
}

fn adapters() -> Adapters {
    Adapters {
        probes: healthy_probes(),
        event_bus: event_bus(),
        clock: Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH)),
        uuid_generator: Arc::new(SequenceUuidGenerator::starting_at(1)),
        metrics: Arc::new(PrometheusMetrics::new()),
        audit: Arc::new(NoAudit),
        access_tokens: Arc::new(UnavailableIssuer),
        verifier: Arc::new(UnavailableVerifier),
        rate_limits: None,
        users: Arc::new(InMemoryUsers::new()),
        pool: connect_lazy(&config("test").database).unwrap(),
        registrations: Arc::new(InMemoryRegistrations::new()),
        confirmations: Arc::new(InMemoryConfirmations::new()),
        hasher: Arc::new(Argon2PasswordHasher::with_params(8, 1, 1)),
        sign_in: sign_in_ports(&config("test")),
        avatars: AvatarPorts::unconnected(&config("test"), Arc::new(FakeObjectStore::new())),
        account_remover: Arc::new(FakeAccountRemover::new(Arc::new(InMemoryUsers::new()))),
        two_factor: two_factor_ports(&config("test")),
        user_cache: CachedUserRepository::new(
            Arc::new(InMemoryUsers::new()),
            Arc::new(FakeKeyValueStore::new(Arc::new(FakeClock::at(
                SystemTime::UNIX_EPOCH,
            )))),
        ),
        social: social_ports(&config("test")),
    }
}

fn app(adapters: Adapters) -> Router {
    router(adapters, &config("test")).unwrap()
}

async fn send(app: &Router, request: Request<Body>) -> Answer {
    let response = app.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    Answer {
        status: parts.status,
        body: String::from_utf8(bytes.to_vec()).unwrap(),
    }
}

fn get(path: &str) -> Request<Body> {
    Request::get(path).body(Body::empty()).unwrap()
}

#[tokio::test]
async fn the_assembled_router_answers_health_and_liveness() {
    let app = app(adapters());

    assert_eq!(
        send(&app, get("/api/health")).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(send(&app, get("/ping")).await.status, StatusCode::OK);
}

#[tokio::test]
async fn the_two_factor_routes_are_wired_and_need_a_token() {
    let app = app(adapters());

    for path in [
        "/api/2fa/setup",
        "/api/2fa/confirm",
        "/api/2fa/disable",
        "/api/2fa/recovery-codes",
    ] {
        let request = Request::post(path)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap();

        assert_eq!(
            send(&app, request).await.status,
            StatusCode::UNAUTHORIZED,
            "{path}"
        );
    }
}

#[tokio::test]
async fn the_graphql_schema_is_served_with_the_ports_in_its_context() {
    let request = Request::post("/api/graphql")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"query":"{ __typename }"}"#))
        .unwrap();

    let answer = send(&app(adapters()), request).await;

    assert_eq!(answer.status, StatusCode::OK);
    let json: Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(json["data"]["__typename"], "Query");
}

#[tokio::test]
async fn a_replaced_probe_decides_the_health_answer() {
    let adapters = adapters().with_probe(Arc::new(StubProbe::failing(Dependency::Database)));

    let answer = send(&app(adapters), get("/api/health")).await;

    assert_eq!(answer.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(
        answer.body.contains("Database is not available"),
        "{}",
        answer.body
    );
    assert!(
        !answer.body.contains("Cache is not working"),
        "{}",
        answer.body
    );
}

#[tokio::test]
async fn a_probe_of_a_dependency_that_is_not_probed_is_not_added() {
    let adapters = adapters().with_probe(Arc::new(StubProbe::failing(Dependency::MessageBroker)));

    let answer = send(&app(adapters), get("/api/health")).await;

    assert_eq!(answer.status, StatusCode::NO_CONTENT, "{}", answer.body);
}

#[tokio::test]
async fn an_unreadable_key_material_fails_readiness_but_not_liveness() {
    let adapters = adapters().with_probe(Arc::new(StubProbe::failing(Dependency::KeyMaterial)));
    let app = app(adapters);

    let readiness = send(&app, get("/api/health")).await;
    let liveness = send(&app, get("/healthz")).await;

    assert_eq!(readiness.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(liveness.status, StatusCode::OK);
    assert_eq!(liveness.body, "pong");
}

#[tokio::test]
async fn the_running_commit_is_answered_to_anyone_and_never_cached() {
    let answer = send(&app(adapters()), get("/version.json")).await;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.body, r#"{"commit":null}"#);
}

#[tokio::test]
async fn with_probe_keeps_the_order_and_the_other_probes() {
    let adapters = adapters().with_probe(Arc::new(StubProbe::failing(Dependency::Cache)));

    let dependencies: Vec<_> = adapters
        .probes
        .iter()
        .map(|probe| probe.dependency())
        .collect();
    assert_eq!(dependencies, ALL);
    let mut outcomes = Vec::new();
    for probe in &adapters.probes {
        outcomes.push(probe.check().await.is_ok());
    }
    assert_eq!(outcomes, [true, false, true]);
}

#[tokio::test]
async fn with_probe_ignores_a_probe_of_a_dependency_that_has_no_slot() {
    let mut bare = adapters();
    bare.probes.truncate(1);

    let adapters = bare.with_probe(Arc::new(StubProbe::failing(Dependency::Cache)));

    let dependencies: Vec<_> = adapters
        .probes
        .iter()
        .map(|probe| probe.dependency())
        .collect();
    assert_eq!(dependencies, [Dependency::Database]);
}

#[tokio::test]
async fn the_production_wiring_probes_every_dependency_without_connecting() {
    let adapters = Adapters::connect(&config("test")).unwrap();

    let dependencies: Vec<_> = adapters
        .probes
        .iter()
        .map(|probe| probe.dependency())
        .collect();
    assert_eq!(dependencies, ALL);
}

#[tokio::test]
async fn an_unparsable_database_url_is_a_database_error() {
    let mut config = config("test");
    config.database.url = "not a url".to_owned();

    let error = Adapters::connect(&config).unwrap_err();

    assert!(matches!(error, BootstrapError::Database(_)), "{error:?}");
}

fn reader() -> UserReader {
    UserReader::new(Arc::new(InMemoryUsers::new()), avatar_urls(&config("test")))
}

fn repository() -> Arc<dyn UserRepository> {
    Arc::new(InMemoryUsers::new())
}

#[tokio::test]
async fn the_registration_slots_register_the_handlers_once() {
    let metrics: Arc<dyn Metrics> = Arc::new(PrometheusMetrics::new());
    let handlers = || {
        (
            create_user_handler(&adapters(), &metrics, &config("test")),
            create_user_batch_handler(&adapters(), &metrics, &config("test")),
            delete_user_handler(&adapters(), &config("test")),
            super::password_reset::handler(&adapters(), &metrics, &config("test")).unwrap(),
            super::password_reset::confirm_handler(&adapters(), &config("test")),
        )
    };
    let (create, batch, delete, reset, confirm) = handlers();
    let commands = register_commands(
        InMemoryCommandBus::new(),
        create,
        batch,
        delete,
        (reset, confirm),
    )
    .unwrap();
    let queries = register_queries(InMemoryQueryBus::new(), &reader(), &repository()).unwrap();

    let (create, batch, delete, reset, confirm) = handlers();
    let command_again =
        register_commands(commands, create, batch, delete, (reset, confirm)).unwrap_err();
    let query_again = register_queries(queries, &reader(), &repository()).unwrap_err();

    assert!(matches!(command_again, BootstrapError::DuplicateHandler(_)));
    assert!(matches!(query_again, BootstrapError::DuplicateHandler(_)));
}

#[tokio::test]
async fn the_profile_slots_register_the_handlers_once() {
    let commands =
        super::profile::register_commands(InMemoryCommandBus::new(), &adapters(), &config("test"))
            .unwrap();
    let queries =
        super::profile::register_queries(InMemoryQueryBus::new(), &repository(), &adapters())
            .unwrap();

    let command_again =
        super::profile::register_commands(commands, &adapters(), &config("test")).unwrap_err();
    let query_again =
        super::profile::register_queries(queries, &repository(), &adapters()).unwrap_err();

    assert!(matches!(command_again, BootstrapError::DuplicateHandler(_)));
    assert!(matches!(query_again, BootstrapError::DuplicateHandler(_)));
}

#[test]
fn avatars_are_served_from_the_public_origin_with_the_prefix_of_the_s3_driver_only() {
    let mut config = config("test");
    config.avatars.public_base_url = "https://cdn.example.com/".to_owned();
    config.avatars.s3_prefix = "avatars/".to_owned();
    let key = AvatarKey::parse("0123456789abcdef0123456789abcdef.webp").unwrap();

    config.avatars.storage_driver = "s3".to_owned();
    let s3 = avatar_urls(&config).url(&key);
    config.avatars.storage_driver = "local".to_owned();
    let local = avatar_urls(&config).url(&key);

    assert_eq!(
        s3,
        "https://cdn.example.com/avatars/0123456789abcdef0123456789abcdef.webp"
    );
    assert_eq!(
        local,
        "https://cdn.example.com/0123456789abcdef0123456789abcdef.webp"
    );
}

#[test]
fn a_duplicate_handler_names_the_message() {
    let error = BootstrapError::from(DuplicateHandler {
        message: "RegisterUser",
    });

    assert!(error.to_string().contains("RegisterUser"), "{error}");
}

#[test]
fn the_database_error_keeps_its_message_and_source() {
    let source = sqlx::Error::Configuration("bad url".into());

    let error = BootstrapError::from(source);

    assert_eq!(error.to_string(), "invalid database settings");
    assert!(std::error::Error::source(&error).is_some());
}

#[tokio::test]
async fn a_replaced_clock_moves_the_tokens_with_it() {
    use test_support::keys::{jwt_private_key_file, jwt_public_key_file};

    let mut args = ServeArgs {
        app_env: Some("test".to_owned()),
        ..ServeArgs::default()
    };
    args.database.url = Some("postgres://app:unused@127.0.0.1:1/app".to_owned());
    args.auth.jwt_private_key_file = Some(jwt_private_key_file().to_str().unwrap().to_owned());
    args.auth.jwt_public_key_file = Some(jwt_public_key_file().to_str().unwrap().to_owned());
    let config = Config::from_args(args).unwrap();
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));

    let adapters = adapters().with_clock(&config, Arc::<FakeClock>::clone(&clock));

    let token = adapters.access_tokens.issue("user-1", "session-1").unwrap();
    assert!(adapters.verifier.verify(&token).is_ok());
    clock.advance(std::time::Duration::from_secs(901));
    assert!(adapters.verifier.verify(&token).is_err());
}

#[tokio::test]
async fn the_lockout_counters_move_to_the_store_of_a_test() {
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    let store = Arc::new(FakeKeyValueStore::new(clock));
    let adapters = adapters().with_lockout_store(&config("test"), store);

    assert!(router(adapters, &config("test")).is_ok());
}

#[tokio::test]
async fn the_sampler_reads_the_gauges_of_the_pool_of_the_adapters() {
    let config = config("test");
    let connected = Adapters::connect(&config).unwrap();

    sampler(&connected, &config).sample().await;

    let sampled = connected.metrics.render();
    assert!(sampled.contains("\nuser_service_db_pool_max_connections 10\n"));
    assert!(sampled.contains("\nuser_service_db_pool_open_connections 0\n"));
    assert!(sampled.contains("\nuser_service_signup_mail_daily_limit 200\n"));
}

#[tokio::test]
async fn both_valkey_clients_count_their_failures_in_the_registry_of_the_process() {
    let mut config = config("test");
    config.valkey.url = "redis://127.0.0.1:1/0".to_owned();
    let connected = Adapters::connect(&config).unwrap();
    let failures = |count: u32| {
        format!(
            "\nuser_service_valkey_call_failures_total{{stage=\"connect\",reason=\"error\"}} {count}\n"
        )
    };
    assert!(connected.metrics.render().contains(&failures(0)));

    let cache = connected
        .probes
        .iter()
        .find(|probe| probe.dependency() == Dependency::Cache)
        .unwrap();
    assert!(cache.check().await.is_err());

    assert!(connected.metrics.render().contains(&failures(1)));
    let stores = Stores::connect(&config, &connected.metrics).unwrap();
    assert!(stores.lockout.get("k").await.is_err());
    assert!(connected.metrics.render().contains(&failures(2)));
}

#[tokio::test]
async fn the_passkey_routes_are_wired_over_the_pool_of_the_adapters() {
    let config = config("test");
    let connected = Adapters::connect(&config).unwrap();
    assert!(!connected.pool.is_closed());

    assert!(router(connected, &config).is_ok());
    assert!(router(adapters(), &config).is_ok());
}

#[tokio::test]
async fn an_open_production_passkey_gate_with_development_settings_is_refused_at_startup() {
    let mut config = config("test");
    config.app_env = crate::config::AppEnv::Prod;
    config.passkey.production_traffic_enabled = true;
    config.passkey.production_monitoring_ready = true;

    let error = router(adapters(), &config).unwrap_err();

    assert!(matches!(error, BootstrapError::Passkey(_)), "{error:?}");
}

#[tokio::test]
async fn the_social_flows_keep_their_states_and_providers_where_a_test_puts_them() {
    let store = Arc::new(FakeKeyValueStore::new(Arc::new(FakeClock::at(
        SystemTime::UNIX_EPOCH,
    ))));

    let adapters = adapters().with_social(store, user_domain::social::SocialProviders::new(vec![]));

    assert!(adapters.social.providers.get("github").is_err());
}

#[tokio::test]
async fn the_dummy_hash_of_the_sign_in_is_made_at_the_cost_of_the_environment() {
    use user_application::command::sign_in::DUMMY_PASSWORD;
    let config = config("test");
    let ports = sign_in_ports(&config);
    let hasher = super::password_hasher(&config);

    assert!(!hasher.needs_rehash(&ports.dummy_hash));
    assert!(
        hasher
            .verify(&ports.dummy_hash, DUMMY_PASSWORD)
            .await
            .unwrap()
    );
}

#[test]
fn the_hasher_queue_is_the_configured_one_or_four_times_the_cpus() {
    let mut config = config("test");
    assert_eq!(config.auth.password_hash_max_waiters, 0);
    assert!(format!("{:?}", super::argon2_hasher(&config)).contains("max_waiters: None"));

    config.auth.password_hash_max_waiters = 7;

    assert!(format!("{:?}", super::argon2_hasher(&config)).contains("max_waiters: Some(7)"));
}

#[test]
fn readiness_requires_the_four_mounted_key_files_in_this_order() {
    let mut config = config("test");
    config.auth.jwt_private_key_file = "/keys/jwt-private.pem".to_owned();
    config.auth.jwt_public_key_file = "/keys/jwt-public.pem".to_owned();
    config.auth.oauth_private_key_file = "/keys/oauth-private.pem".to_owned();
    config.auth.oauth_public_key_file = "/keys/oauth-public.pem".to_owned();

    assert_eq!(
        key_files(&config),
        [
            "/keys/jwt-private.pem",
            "/keys/jwt-public.pem",
            "/keys/oauth-private.pem",
            "/keys/oauth-public.pem",
        ]
        .map(std::path::PathBuf::from)
    );
}

#[tokio::test]
async fn the_rate_limiters_exist_only_over_buckets() {
    let mut config = config("test");
    config.max_body_bytes = 4_321;
    let without = adapters();
    let mut with = adapters();
    with.rate_limits = Some(Arc::new(
        shared_application::rate_limit::InMemoryBuckets::new(),
    ));

    assert!(rate_limit_state(&without, &config).unwrap().is_none());
    let state = rate_limit_state(&with, &config).unwrap().unwrap();
    assert_eq!(state.max_body, 4_321);
}

#[tokio::test]
async fn the_passkey_gate_opens_only_in_production_with_traffic_and_monitoring_both_on() {
    for (traffic, monitoring) in [(true, false), (false, true), (false, false)] {
        let mut config = config("test");
        config.app_env = crate::config::AppEnv::Prod;
        config.passkey.production_traffic_enabled = traffic;
        config.passkey.production_monitoring_ready = monitoring;

        assert!(
            router(adapters(), &config).is_ok(),
            "traffic {traffic}, monitoring {monitoring}"
        );
    }
}

/// Every file of the production sources of the workspace that builds a pool, with the number of
/// pools it builds, relative to the `crates` directory.
///
/// The web process builds its pool in [`Adapters::connect`] and hands clones of it to every
/// adapter. It has a second, small one in `bootstrap/stores.rs`: the standby of Valkey, which must
/// neither take a connection from the features nor wait as long as they may; each worker command builds the one pool of its process. A file that is not listed
/// here must not call `connect_lazy`, `connect_lazy_as`, `connect_lazy_with` or `PgPool::connect`,
/// and must not name `PgPoolOptions`, so that a handler can never open a pool of its own and
/// multiply `DATABASE_MAX_CONNECTIONS` behind the pooler. `shared/infrastructure/src/persistence/pool.rs`
/// is the one builder that every caller goes through and is not counted.
const POOL_BUILDERS: [(&str, usize); 11] = [
    ("service/src/bootstrap.rs", 1),
    ("service/src/bootstrap/stores.rs", 1),
    ("service/src/command/consume.rs", 1),
    ("service/src/command/mail_relay.rs", 1),
    ("service/src/command/migrate.rs", 1),
    ("service/src/command/outbox_relay.rs", 1),
    ("service/src/command/reap.rs", 1),
    ("service/src/command/register_oauth_client.rs", 1),
    ("service/src/command/replay_outbox.rs", 1),
    ("service/src/command/seed_oauth_client.rs", 1),
    ("service/src/command/seed_schemathesis.rs", 1),
];

/// The one file that builds the pools, which every other file goes through.
const POOL_BUILDER_OF_THE_WORKSPACE: &str = "shared/infrastructure/src/persistence/pool.rs";

/// The production sources under `dir`: no `tests.rs` and no `tests` directory.
fn production_sources(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        if path.is_dir() && name != "tests" {
            production_sources(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") && name != "tests.rs"
        {
            found.push(path);
        }
    }
}

/// The production sources of every crate under `dir`: the files of each `src` directory.
fn workspace_sources(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        if !path.is_dir() || name == "tests" || name == "target" {
            continue;
        }
        if name == "src" {
            production_sources(&path, found);
        } else {
            workspace_sources(&path, found);
        }
    }
}

/// How many pools a line builds: a call of one of the builders of the pool, or of sqlx itself.
fn pools_built_by(line: &str) -> usize {
    [
        "connect_lazy(",
        "connect_lazy_as(",
        "connect_lazy_with(",
        "PgPool::connect",
        "PgPoolOptions",
    ]
    .iter()
    .filter(|pattern| line.contains(**pattern))
    .count()
    .min(1)
}

#[test]
fn only_the_listed_files_build_a_pool() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let root = root.canonicalize().unwrap();
    let mut sources = Vec::new();
    workspace_sources(&root, &mut sources);

    let mut builders: Vec<(String, usize)> = sources
        .iter()
        .filter_map(|path| {
            let calls = std::fs::read_to_string(path)
                .unwrap()
                .lines()
                .map(str::trim_start)
                .filter(|line| !line.starts_with("use ") && !line.starts_with("//"))
                .map(pools_built_by)
                .sum::<usize>();
            let name = path
                .strip_prefix(&root)
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned();
            (calls > 0 && name != POOL_BUILDER_OF_THE_WORKSPACE).then_some((name, calls))
        })
        .collect();
    builders.sort();

    let expected: Vec<(String, usize)> = POOL_BUILDERS
        .iter()
        .map(|(file, calls)| ((*file).to_owned(), *calls))
        .collect();
    assert_eq!(builders, expected);
}
