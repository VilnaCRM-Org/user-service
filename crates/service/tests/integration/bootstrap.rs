//! The production wiring in process: `Adapters::connect` and `bootstrap::router` against the
//! compose services, dispatched without a socket.

use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use clap::Parser as _;
use health_check_domain::Dependency;
use http_body_util::BodyExt as _;
use serde_json::Value;
use service::bootstrap::{Adapters, router};
use service::cli::{Cli, Command};
use service::config::Config;
use tower::ServiceExt as _;

use crate::support::{database_url, from_environment, jwt_fixture, silent_listener};

/// The configuration as the binary reads it from the environment, with long budgets for what must
/// succeed: the tests prove the wiring, not how fast a loaded machine opens the first connection.
/// The order the configuration requires holds (request > probe >= acquire and operation).
fn config() -> Config {
    let Command::Serve(args) = Cli::parse_from(["service", "serve", "--app-env", "dev"]).command
    else {
        panic!("`serve` arguments expected");
    };
    let mut config = Config::from_args(args).unwrap();
    config.database.acquire_timeout = Duration::from_secs(30);
    config.health_probe_timeout = Duration::from_secs(40);
    config.request_timeout = Duration::from_secs(60);
    if let Some(url) = from_environment("VALKEY_URL") {
        config.valkey.url = url.into_string().unwrap();
    }
    if let Some(servers) = from_environment("KAFKA_BOOTSTRAP_SERVERS") {
        config.kafka.bootstrap_servers = servers.into_string().unwrap();
    }
    config.auth.jwt_private_key_file = jwt_fixture("private.pem").display().to_string();
    config.auth.jwt_public_key_file = jwt_fixture("public.pem").display().to_string();
    config.auth.oauth_private_key_file = jwt_fixture("other-private.pem").display().to_string();
    config.auth.oauth_public_key_file = jwt_fixture("public.pem").display().to_string();
    config
}

/// Builds a new application instance from the production wiring and sends one request to it.
async fn send(config: &Config, request: Request<Body>) -> (StatusCode, Value) {
    let adapters = Adapters::connect(config).unwrap();
    let response = router(adapters, config)
        .unwrap()
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, body)
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn health_is_204_through_the_real_probes(pool: sqlx::PgPool) {
    let mut config = config();
    config.database.url = database_url(&pool).await;

    let health = Request::get("/api/health").body(Body::empty()).unwrap();

    let (status, body) = send(&config, health).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn health_stays_204_while_no_broker_answers(pool: sqlx::PgPool) {
    let mut config = config();
    config.database.url = database_url(&pool).await;
    config.kafka.bootstrap_servers = "127.0.0.1:1".to_owned();

    let health = Request::get("/api/health").body(Body::empty()).unwrap();

    let (status, body) = send(&config, health).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
}

#[tokio::test]
async fn connect_makes_no_network_access_and_orders_the_probes() {
    let listener = silent_listener();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut config = config();
    config.database.url = format!("postgres://app:unused@127.0.0.1:{port}/app");

    let adapters = Adapters::connect(&config).unwrap();

    let dependencies: Vec<_> = adapters
        .probes
        .iter()
        .map(|probe| probe.dependency())
        .collect();
    assert_eq!(
        dependencies,
        [
            Dependency::Database,
            Dependency::Cache,
            Dependency::KeyMaterial
        ]
    );
    let accepted = listener.accept();
    assert_eq!(accepted.unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
}

#[tokio::test]
async fn a_missing_authority_of_valkey_stops_the_wiring() {
    let mut config = config();
    config.valkey.url = "rediss://valkey:6379/0".to_owned();
    config.valkey.ssl_ca_file = "/nonexistent/ca.crt".to_owned();

    let error = Adapters::connect(&config).unwrap_err().to_string();

    assert!(error.contains("VALKEY_SSL_CA_FILE"), "{error}");
    assert!(!error.contains("nonexistent"), "{error}");
}

#[tokio::test]
async fn a_sasl_protocol_without_a_mechanism_stops_the_wiring() {
    let mut config = config();
    config.kafka.security_protocol = "sasl_ssl".to_owned();
    config.kafka.sasl_mechanism = String::new();

    let error = Adapters::connect(&config).unwrap_err();

    assert!(
        error.to_string().contains("KAFKA_SASL_MECHANISM"),
        "{error}"
    );
}
