//! `redrive` and `consume` against the broker of the stack: a dry run can be followed by a redrive
//! at once, and the consumer exports what waits for it and for the operator.

use std::process::{Child, Stdio};
use std::time::{Duration, UNIX_EPOCH};

use krafka::admin::{
    CreateTopicsOptions, ListConsumerGroupOffsetsOptions, ListOffsetsOptions, NewTopic, OffsetSpec,
    TopicPartition,
};
use shared_domain::Clock as _;
use shared_domain::port::messaging::{MessagePublisher as _, OutgoingRecord};
use shared_infrastructure::clock::SystemClock;
use shared_infrastructure::kafka::{KafkaSecurity, KafkaSettings, KrafkaPublisher};
use sqlx::PgPool;

use crate::support::{Scratch, database_url, from_environment, stack_with, stderr, stdout, worker};

/// The name of a consumer group that no other run has used.
fn fresh_group(purpose: &str) -> String {
    let nanos = SystemClock
        .now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("it-{purpose}-{}-{nanos}", std::process::id())
}

fn bootstrap_servers() -> String {
    from_environment("KAFKA_BOOTSTRAP_SERVERS")
        .unwrap()
        .into_string()
        .unwrap()
}

/// Creates `topic` with its retry and dead-letter topics, with one partition each.
async fn create_with_dead_letters(topic: &str) {
    let kafka = krafka::Kafka::builder(bootstrap_servers())
        .connect()
        .await
        .unwrap();
    let names = [
        topic.to_owned(),
        format!("{topic}.retry"),
        format!("{topic}.dlq"),
    ];
    let created = kafka
        .admin()
        .create_topics(
            names.map(|name| NewTopic::new(name, 1, 1).unwrap()),
            CreateTopicsOptions::default(),
        )
        .await
        .unwrap();
    assert!(created.values().all(Result::is_ok), "{created:?}");
    drop(kafka);
}

/// The envelope of the parked event, with the identity that its headers name.
const PARKED: &[u8] = br#"{"id":"00000000-0000-4000-8000-000000000001","type":"user.registered","occurredAt":"2026-12-01T00:00:00Z","data":{}}"#;

async fn park(topic: &str) {
    publish(&format!("{topic}.dlq"), PARKED, "user.registered").await;
}

/// Writes `payload` to `topic` with the identity headers of the parked event.
async fn publish(topic: &str, payload: &[u8], event_type: &str) {
    let publisher = KrafkaPublisher::new(KafkaSettings {
        bootstrap_servers: bootstrap_servers(),
        client_id: "user-service".to_owned(),
        security: KafkaSecurity::Plaintext,
        ca_file: None,
        request_timeout: Duration::from_secs(10),
    });
    publisher
        .publish(OutgoingRecord {
            topic: topic.to_owned(),
            key: None,
            payload: payload.to_vec(),
            headers: vec![
                (
                    "x-event-id".to_owned(),
                    b"00000000-0000-4000-8000-000000000001".to_vec(),
                ),
                ("x-event-type".to_owned(), event_type.as_bytes().to_vec()),
            ],
        })
        .await
        .unwrap();
    drop(publisher);
}

#[sqlx::test(migrations = false)]
async fn a_redrive_runs_right_after_its_dry_run_and_asks_before_it_reads_from_the_oldest(
    pool: PgPool,
) {
    // A topic of its own, so that exactly one dead letter waits and nobody else reads it.
    let group = fresh_group("redrive");
    let topic = format!("{group}.events");
    let topic = topic.as_str();
    create_with_dead_letters(topic).await;
    park(topic).await;
    let url = database_url(&pool).await;
    let mut variables = stack_with(&url);
    variables.push(("KAFKA_CONSUMER_GROUP", group));
    let variables: Vec<(&str, &str)> = variables
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let scratch = Scratch::new();
    let redrive = |extra: &[&str]| {
        let mut arguments = vec!["redrive", "--topic", topic, "--limit", "1"];
        arguments.extend_from_slice(extra);
        scratch.run(&arguments, &variables)
    };

    let listed = redrive(&["--dry-run"]);
    let refused = redrive(&[]);
    let published = redrive(&["--from-oldest"]);
    let continued = redrive(&[]);

    assert_eq!(listed.status.code(), Some(0), "{}", stderr(&listed));
    assert!(stdout(&listed).contains("needs --from-oldest"));
    assert_eq!(refused.status.code(), Some(1), "{}", stdout(&refused));
    assert!(stderr(&refused).contains("holds no committed offset"));
    assert_eq!(published.status.code(), Some(0), "{}", stderr(&published));
    assert!(
        stdout(&published).contains("redriven 1 message(s)"),
        "{}",
        stdout(&published)
    );
    assert_eq!(continued.status.code(), Some(0), "{}", stderr(&continued));
    assert!(stdout(&continued).contains("redriven 0 message(s)"));
}

/// The offset that `group` committed for the one partition of `topic`.
async fn committed(group: &str, topic: &str) -> Option<i64> {
    let kafka = krafka::Kafka::builder(bootstrap_servers())
        .connect()
        .await
        .unwrap();
    let partition = TopicPartition::new(topic, 0);
    let listed = kafka
        .admin()
        .list_consumer_group_offsets(
            group,
            ListConsumerGroupOffsetsOptions::default().partitions(vec![partition.clone()]),
        )
        .await
        .unwrap();
    let offset = listed[&partition].as_ref().unwrap().offset;
    drop(kafka);
    offset
}

/// Waits until the one partition of `topic` holds `records` records.
async fn wait_for_records(topic: &str, records: i64) {
    let kafka = krafka::Kafka::builder(bootstrap_servers())
        .connect()
        .await
        .unwrap();
    let partition = TopicPartition::new(topic, 0);
    let started = tokio::time::Instant::now();
    loop {
        let listed = kafka
            .admin()
            .list_offsets(
                vec![(partition.clone(), OffsetSpec::Latest)],
                ListOffsetsOptions::default(),
            )
            .await
            .unwrap();
        if listed[&partition].as_ref().unwrap().offset >= records {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(30), "{topic}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    drop(kafka);
}

#[sqlx::test(migrations = false)]
async fn what_a_redrive_published_stays_published_once_when_it_is_disturbed(pool: PgPool) {
    let group = fresh_group("disturbed");
    let redrive_group = format!("{group}.redrive");
    let topic = format!("{group}.events");
    let topic = topic.as_str();
    create_with_dead_letters(topic).await;
    let url = database_url(&pool).await;
    let mut variables = stack_with(&url);
    variables.push(("KAFKA_CONSUMER_GROUP", group));
    let variables: Vec<(&str, &str)> = variables
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let scratch = Scratch::new();
    // The limit is above what waits, so the run goes on polling after it published.
    let arguments = ["redrive", "--topic", topic, "--limit", "5", "--from-oldest"];
    let start = || -> Child {
        scratch
            .service(&arguments, &variables)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };

    // A second redrive while the first one still polls.
    park(topic).await;
    let first = start();
    wait_for_records(topic, 1).await;
    let second = scratch.run(&arguments, &variables);
    let first = first.wait_with_output().unwrap();
    assert!(
        !stdout(&second).contains("redriven 1"),
        "{}",
        stdout(&second)
    );
    assert_eq!(first.status.code(), Some(0), "{}", stderr(&first));

    // Ctrl-C while it waits for more.
    park(topic).await;
    let mut interrupted = start();
    wait_for_records(topic, 2).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let signal = std::process::Command::new("kill")
        .args(["-INT", &interrupted.id().to_string()])
        .status()
        .unwrap();
    assert!(signal.success());
    assert!(
        !interrupted.wait().unwrap().success(),
        "it had ended already"
    );
    // What it published is committed, so no later run starts before it. Another run cannot be asked
    // at once: the killed member keeps the partition until its session ends.
    assert_eq!(
        committed(&redrive_group, &format!("{topic}.dlq")).await,
        Some(2)
    );
    wait_for_records(topic, 2).await;
}

/// The value of the sample `name` in an exposition.
fn sample(exposition: &str, name: &str) -> f64 {
    exposition
        .lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix(' '))
        .map_or(0.0, |value| value.parse().unwrap())
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn consume_exports_the_dead_letters_and_when_it_last_read_the_broker(pool: PgPool) {
    park("user.events.v1").await;
    let url = database_url(&pool).await;
    let scratch = Scratch::new();
    let heartbeat = scratch.path().join("heartbeat").display().to_string();
    let mut variables = stack_with(&url);
    variables.extend([
        ("KAFKA_CONSUMER_GROUP", fresh_group("consume")),
        ("WORKER_HEARTBEAT_FILE", heartbeat),
    ]);
    let variables: Vec<(&str, &str)> = variables
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let server = worker(&scratch, "consume", &variables);

    let started = tokio::time::Instant::now();
    let exposition = loop {
        let text = server.management_get("/metrics").body;
        if sample(
            &text,
            "user_service_consumer_backlog_last_success_timestamp_seconds",
        ) > 0.0
        {
            break text;
        }
        assert!(started.elapsed() < Duration::from_secs(60), "{text}");
        tokio::time::sleep(Duration::from_millis(200)).await;
    };

    // A group that never redrove has every dead letter waiting.
    assert!(sample(&exposition, "user_service_dead_letter_messages") >= 1.0);
    assert!(exposition.contains("\nuser_service_consumer_lag "));
    server.signal("KILL");
    drop(server);
}

/// S14.17: the event was parked twice, as a crash between the publish and the commit of the
/// consumer leaves it, so the redrive publishes it twice; the consumer applies it once.
#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn a_dead_letter_that_was_redriven_is_applied_once(pool: PgPool) {
    let group = fresh_group("applied");
    let topic = format!("{group}.events");
    create_with_dead_letters(&topic).await;
    park(&topic).await;
    park(&topic).await;
    let url = database_url(&pool).await;
    let scratch = Scratch::new();
    let heartbeat = scratch.path().join("heartbeat").display().to_string();
    let mut variables = stack_with(&url);
    variables.extend([
        ("KAFKA_CONSUMER_GROUP", group.clone()),
        ("KAFKA_EVENTS_TOPIC", topic.clone()),
        ("WORKER_HEARTBEAT_FILE", heartbeat),
    ]);
    let variables: Vec<(&str, &str)> = variables
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();

    let redriven = scratch.run(
        &[
            "redrive",
            "--topic",
            &topic,
            "--limit",
            "2",
            "--from-oldest",
        ],
        &variables,
    );
    assert!(
        stdout(&redriven).contains("redriven 2 message(s)"),
        "{} {}",
        stdout(&redriven),
        stderr(&redriven)
    );
    let server = worker(&scratch, "consume", &variables);
    let started = tokio::time::Instant::now();
    while committed(&group, &topic).await != Some(2) {
        assert!(started.elapsed() < Duration::from_secs(60), "not consumed");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    let exposition = server.management_get("/metrics").body;
    let done: i64 =
        sqlx::query_scalar("SELECT count(*) FROM processed_messages WHERE status = 'done'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        (
            done,
            sample(&exposition, "user_service_users_registered_total").to_bits()
        ),
        (1, 1.0_f64.to_bits()),
        "{exposition}"
    );
    server.signal("KILL");
    drop(server);
}

/// S14.17: a message whose subscriber keeps failing is retried and then parked with its error.
#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn a_message_that_keeps_failing_lands_in_the_dead_letters_with_its_error(pool: PgPool) {
    let group = fresh_group("parked");
    let topic = format!("{group}.events");
    create_with_dead_letters(&topic).await;
    // The cleanup of the mail records cannot run: every attempt fails and could succeed later.
    sqlx::query("DROP TABLE mail_deliveries")
        .execute(&pool)
        .await
        .unwrap();
    let url = database_url(&pool).await;
    let scratch = Scratch::new();
    let heartbeat = scratch.path().join("heartbeat").display().to_string();
    let mut variables = stack_with(&url);
    variables.extend([
        ("KAFKA_CONSUMER_GROUP", group),
        ("KAFKA_EVENTS_TOPIC", topic.clone()),
        ("KAFKA_RETRY_DELAY_MS", "100".to_owned()),
        ("CONSUMER_MAX_ATTEMPTS", "2".to_owned()),
        ("WORKER_HEARTBEAT_FILE", heartbeat),
    ]);
    let variables: Vec<(&str, &str)> = variables
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let deleted = br#"{"id":"00000000-0000-4000-8000-000000000001","type":"user.deleted","occurredAt":"2026-12-01T00:00:00Z","data":{"userId":"00000000-0000-4000-8000-000000000002","avatarKey":null}}"#;
    publish(&topic, deleted, "user.deleted").await;
    let server = worker(&scratch, "consume", &variables);

    let started = tokio::time::Instant::now();
    let listed = loop {
        let dry_run = scratch.run(
            &["redrive", "--topic", &topic, "--limit", "1", "--dry-run"],
            &variables,
        );
        let text = stdout(&dry_run);
        if text.contains("listed 1 message(s)") {
            break text;
        }
        assert!(started.elapsed() < Duration::from_secs(60), "{text}");
        tokio::time::sleep(Duration::from_millis(200)).await;
    };

    assert!(listed.contains("class=transient attempts=2"), "{listed}");
    server.signal("KILL");
    drop(server);
}

/// The relay of a deployment with wrong broker settings: its heartbeat never appears, so its
/// startup probe fails and the rollout stops at it. The publish failures are still counted.
#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn the_relay_does_not_start_beating_while_no_broker_answers(pool: PgPool) {
    sqlx::query(
        "INSERT INTO outbox_messages (id, topic, record_key, event_type, payload, occurred_at) \
         VALUES (gen_random_uuid(), 'user.events.v1', 'key', 'user.registered', '{}', now())",
    )
    .execute(&pool)
    .await
    .unwrap();
    let url = database_url(&pool).await;
    let scratch = Scratch::new();
    let heartbeat = scratch.path().join("heartbeat");
    let mut variables = stack_with(&url);
    variables.extend([
        ("KAFKA_BOOTSTRAP_SERVERS", "127.0.0.1:1".to_owned()),
        ("WORKER_HEARTBEAT_FILE", heartbeat.display().to_string()),
    ]);
    let variables: Vec<(&str, &str)> = variables
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let server = worker(&scratch, "outbox-relay", &variables);

    let started = tokio::time::Instant::now();
    let failures = "user_service_outbox_publish_failures_total{reason=\"broker\"}";
    loop {
        if sample(&server.management_get("/metrics").body, failures) >= 2.0 {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(60), "not counted");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    assert!(!heartbeat.exists());
    assert_eq!(server.terminate().code, Some(0));
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn the_relay_beats_once_the_broker_has_answered(pool: PgPool) {
    let url = database_url(&pool).await;
    let scratch = Scratch::new();
    let heartbeat = scratch.path().join("heartbeat");
    let mut variables = stack_with(&url);
    variables.push(("WORKER_HEARTBEAT_FILE", heartbeat.display().to_string()));
    let variables: Vec<(&str, &str)> = variables
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let server = worker(&scratch, "outbox-relay", &variables);

    let started = tokio::time::Instant::now();
    while !heartbeat.exists() {
        assert!(started.elapsed() < Duration::from_secs(60), "no heartbeat");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    assert_eq!(server.terminate().code, Some(0));
}
