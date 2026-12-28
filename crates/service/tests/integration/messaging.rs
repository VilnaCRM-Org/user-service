//! Kafka, the outbox and the flags through the assembled service.

use std::io::ErrorKind;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use clap::Parser as _;
use health_check_domain::Dependency;
use http_body_util::BodyExt as _;
use serde_json::Value;
use service::bootstrap::{Adapters, router};
use service::cli::{Cli, Command};
use service::config::Config;
use shared_domain::UuidGenerator as _;
use shared_domain::port::consumption::{IncomingRecord, MessageSource as _};
use shared_domain::port::messaging::{MessagePublisher as _, OutgoingRecord};
use shared_infrastructure::id::UuidV7Generator;
use shared_infrastructure::kafka::{
    KafkaSecurity, KafkaSettings, KrafkaPublisher, KrafkaSource, SourceConfig,
};
use sqlx::{PgPool, Row as _};
use test_support::probe::StubProbe;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::time::Instant;
use tower::ServiceExt as _;

use crate::support::{
    Scratch, database_url, kafka_servers, serve, silent_listener, stack_with, stderr, stdout,
    worker,
};

const TRACE_ID: &str = "0af7651916cd43dd8448eb211c80319c";

fn config(database: &str, brokers: Option<&str>) -> Config {
    let Command::Serve(mut args) = Cli::parse_from(["service", "serve"]).command else {
        panic!("`serve` arguments expected");
    };
    args.database.url = Some(database.to_owned());
    args.kafka.bootstrap_servers = brokers.map(str::to_owned);
    Config::from_args(args).unwrap()
}

fn create(name: &str) -> Request<Body> {
    let body = serde_json::json!({ "name": name, "description": "d" }).to_string();
    Request::post("/api/example_api_resources")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap()
}

#[tokio::test]
async fn health_requests_with_a_dead_broker_are_fast_and_reach_for_nothing() {
    let broker = silent_listener();
    broker.set_nonblocking(true).unwrap();
    let address = broker.local_addr().unwrap().to_string();
    let config = config("postgres://app:unused@127.0.0.1:1/app", Some(&address));
    let adapters = Adapters::connect(&config)
        .await
        .unwrap()
        .with_probe(std::sync::Arc::new(StubProbe::healthy(
            Dependency::Database,
        )));
    let app = router(adapters, &config).unwrap();
    let started = Instant::now();

    for _ in 0..100 {
        let request = Request::get("/api/health").body(Body::empty()).unwrap();
        let answer = app.clone().oneshot(request).await.unwrap();
        assert_eq!(answer.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(broker.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
}

/// A flag relay that answers every evaluation with "on"; returns its base URL.
#[expect(
    clippy::disallowed_methods,
    reason = "the stub relay is the server that the subject talks to"
)]
async fn flag_relay() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let body = r#"{"key":"k","value":true,"reason":"STATIC","variant":"on"}"#;
        let response = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\
             connection: close\r\n\r\n{body}",
            body.len()
        );
        loop {
            let (mut stream, _peer) = listener.accept().await.unwrap();
            let mut request = [0_u8; 4096];
            let _read = stream.read(&mut request).await.unwrap();
            let _written = stream.write_all(response.as_bytes()).await;
        }
    });
    url
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn a_flag_of_the_relay_changes_what_the_example_slice_does(pool: PgPool) {
    let mut config = config(&database_url(&pool).await, None);
    config.flags.ofrep_url = Some(flag_relay().await);
    config.flags.timeout = Duration::from_secs(10);
    config.database.acquire_timeout = Duration::from_secs(30);
    config.request_timeout = Duration::from_secs(60);
    let adapters = Adapters::connect(&config).await.unwrap();

    let answer = router(adapters, &config)
        .unwrap()
        .oneshot(create("  padded  "))
        .await
        .unwrap();

    assert_eq!(answer.status(), StatusCode::CREATED);
    let bytes = answer.into_body().collect().await.unwrap().to_bytes();
    let created: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(created["name"], "padded");
}

fn kafka_settings() -> KafkaSettings {
    KafkaSettings {
        bootstrap_servers: kafka_servers(),
        client_id: "integration".to_owned(),
        security: KafkaSecurity::Plaintext,
        request_timeout: Duration::from_secs(10),
        tls_ca_file: None,
    }
}

/// The record of `key` on the events topic, read from its start by a group of its own.
async fn record_of(key: &str) -> IncomingRecord {
    let reader = KrafkaSource::new(
        kafka_settings(),
        SourceConfig {
            group: format!("reader-{}", UuidV7Generator.generate()),
            topics: vec!["service.events.v1".to_owned()],
            max_records: 100,
        },
    );
    let deadline = Instant::now().checked_add(Duration::from_secs(60)).unwrap();
    let mut found = None;
    while found.is_none() {
        assert!(Instant::now() < deadline, "no record of {key}");
        let records = reader.poll(Duration::from_millis(500)).await.unwrap();
        found = records
            .into_iter()
            .find(|record| record.key.as_deref() == Some(key));
    }
    drop(reader);
    found.unwrap()
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn without_the_outbox_the_api_is_ready_when_the_broker_answers(pool: PgPool) {
    let url = database_url(&pool).await;
    let brokers = kafka_servers();
    let mut variables = stack_with(&url);
    variables.extend([
        ("APP_ENV", "test".to_owned()),
        ("KAFKA_BOOTSTRAP_SERVERS", brokers),
    ]);
    let variables: Vec<(&str, &str)> = variables
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let scratch = Scratch::new();
    let api = serve(&scratch, &variables);

    // Only the broker monitor of `serve` can turn the broker healthy.
    let deadline = Instant::now().checked_add(Duration::from_secs(30)).unwrap();
    while api.request("GET", "/api/health", &[], "").status != 204 {
        assert!(Instant::now() < deadline, "the broker never became healthy");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert_eq!(api.terminate().code, Some(0));
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn a_created_resource_travels_through_the_outbox_the_topic_and_the_consumer(pool: PgPool) {
    let url = database_url(&pool).await;
    let brokers = kafka_servers();
    let group = format!("it-{}", UuidV7Generator.generate());
    let mut variables = stack_with(&url);
    variables.extend([
        ("APP_ENV", "test".to_owned()),
        ("KAFKA_BOOTSTRAP_SERVERS", brokers),
        ("KAFKA_CONSUMER_GROUP", group),
        ("OUTBOX_ENABLED", "true".to_owned()),
        ("OUTBOX_POLL_INTERVAL_MS", "100".to_owned()),
        ("WORKER_HEARTBEAT_FILE", "beat".to_owned()),
    ]);
    let variables: Vec<(&str, &str)> = variables
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let scratch = Scratch::new();
    // The API sees no broker at all: with the outbox on it stays ready and takes writes.
    let mut without_broker = variables.clone();
    without_broker.push(("KAFKA_BOOTSTRAP_SERVERS", "127.0.0.1:1"));
    let api = serve(&scratch, &without_broker);
    let health = api.request("GET", "/api/health", &[], "");
    assert_eq!(health.status, 204, "{}", health.body);

    let traceparent = format!("00-{TRACE_ID}-b7ad6b7169203331-01");
    let created = api.request(
        "POST",
        "/api/example_api_resources",
        &[
            ("content-type", "application/json"),
            ("traceparent", &traceparent),
        ],
        r#"{"name":"Travels","description":"d"}"#,
    );
    assert_eq!(created.status, 201, "{}", created.body);
    let id = serde_json::from_str::<Value>(&created.body).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let row = sqlx::query(
        "SELECT id::text AS event_id, trace_parent, published_at IS NULL AS pending \
         FROM outbox_messages WHERE record_key = $1",
    )
    .bind(&id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(row.get::<bool, _>("pending"));
    assert!(row.get::<String, _>("trace_parent").contains(TRACE_ID));

    let relay = worker(&scratch, "outbox-relay", &variables);
    let record = record_of(&id).await;
    let header = String::from_utf8(record.header("traceparent").unwrap().to_vec()).unwrap();
    assert!(header.contains(TRACE_ID), "{header}");

    let mut consumer = worker(&scratch, "consume", &variables);
    let event_id: String = row.get("event_id");
    loop {
        let line = consumer
            .read_until("integration event consumed")
            .pop()
            .unwrap();
        if line["event_id"] == event_id.as_str() {
            break;
        }
    }
    let alive = scratch.run(&["healthcheck", "--worker"], &variables);
    assert_eq!(alive.status.code(), Some(0));
    assert_eq!(consumer.management_get("/metrics").status, 200);

    for process in [consumer, relay, api] {
        assert_eq!(process.terminate().code, Some(0));
    }
}

/// A broker that the test stack runs, with a redrive group of its own.
fn redrive_stack(brokers: &str, group: &str) -> [(&'static str, String); 5] {
    [
        (
            "DATABASE_URL",
            "postgres://app:unused@127.0.0.1:1/app".to_owned(),
        ),
        ("APP_ENV", "test".to_owned()),
        ("KAFKA_BOOTSTRAP_SERVERS", brokers.to_owned()),
        ("KAFKA_CONSUMER_GROUP", group.to_owned()),
        ("KAFKA_DELIVERY_TIMEOUT_MS", "5000".to_owned()),
    ]
}

fn run_redrive(variables: &[(&str, String)]) -> std::process::Output {
    let variables: Vec<(&str, &str)> = variables
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    Scratch::new().run(&["redrive", "--dry-run", "--limit", "1000"], &variables)
}

#[tokio::test]
async fn the_redrive_command_lists_the_dead_letters_of_the_events_topic() {
    let event_id = UuidV7Generator.generate().to_string();
    let publisher = KrafkaPublisher::new(kafka_settings());
    publisher
        .publish(OutgoingRecord {
            topic: "service.events.v1.dlq".to_owned(),
            key: Some(event_id.clone()),
            payload: b"{}".to_vec(),
            headers: vec![("x-event-id".to_owned(), event_id.clone().into_bytes())],
        })
        .await
        .unwrap();
    drop(publisher);
    let group = format!("it-{}", UuidV7Generator.generate());

    let listed = run_redrive(&redrive_stack(&kafka_servers(), &group));

    assert_eq!(listed.status.code(), Some(0), "{}", stderr(&listed));
    assert!(stdout(&listed).contains(&format!("event_id={event_id}")));
}

#[test]
fn a_redrive_without_a_broker_fails() {
    let mut variables = redrive_stack("127.0.0.1:1", "it-unreachable");
    variables[4].1 = "1000".to_owned();

    let failed = run_redrive(&variables);

    assert_eq!(failed.status.code(), Some(1));
}

/// A worker that cannot serve its metrics stops: without them nothing would raise an alert.
#[test]
fn a_worker_whose_management_port_is_taken_fails() {
    let taken = silent_listener();
    let port = taken.local_addr().unwrap().port().to_string();
    let mut variables = redrive_stack(&kafka_servers(), "it-taken").to_vec();
    variables.extend([
        ("APP_HOST", "127.0.0.1".to_owned()),
        ("MANAGEMENT_PORT", port),
    ]);
    let variables: Vec<(&str, &str)> = variables
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();

    let failed = Scratch::new().run(&["consume"], &variables);

    assert_eq!(failed.status.code(), Some(1));
    assert!(stdout(&failed).contains("worker failed"));
    drop(taken);
}

#[test]
fn a_worker_without_a_heartbeat_is_not_alive() {
    let checked = Scratch::new().run(&["healthcheck", "--worker"], &[]);

    assert_eq!(checked.status.code(), Some(1));
}
