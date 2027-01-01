use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rstest::rstest;
use shared_domain::NoMetrics;
use shared_domain::port::kv::{KeyValueError, KeyValueStore as _, Window};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::time::Instant;

use super::{
    IDLE_PROBE, InvalidValkeyUrl, ValkeySettings, ValkeyStore, declare_metrics, is_lost, left_of,
    millis, needs_a_probe, window_of, within,
};
use crate::telemetry::PrometheusMetrics;
use crate::telemetry::log::tests::capture;

const RETRY_AFTER: Duration = Duration::from_secs(3);

fn settings(url: &str) -> ValkeySettings {
    ValkeySettings {
        url: url.to_owned(),
        connect_timeout: Duration::from_millis(200),
        command_timeout: Duration::from_millis(200),
        retry_after: RETRY_AFTER,
        ca_pem: None,
    }
}

#[rstest]
#[case(Duration::ZERO, 1)]
#[case(Duration::from_micros(10), 1)]
#[case(Duration::from_secs(60), 60_000)]
#[case(Duration::MAX, i64::MAX)]
fn the_expiry_is_whole_milliseconds_and_never_zero(#[case] duration: Duration, #[case] ms: i64) {
    assert_eq!(millis(duration), ms);
}

#[rstest]
#[case::just_used(Duration::ZERO, false)]
#[case::idle_for_exactly_the_limit(IDLE_PROBE, false)]
#[case::idle_a_moment_longer(IDLE_PROBE.saturating_add(Duration::from_nanos(1)), true)]
fn a_connection_is_checked_once_it_was_idle_for_longer_than_the_limit(
    #[case] idle: Duration,
    #[case] checked: bool,
) {
    assert_eq!(needs_a_probe(idle), checked);
}

/// An error reply keeps the connection and a late reply says nothing about it; every other failure
/// of the socket lost it, whether or not the client knows the kind as a dropped connection.
#[rstest]
#[case::reset(io_error(std::io::ErrorKind::ConnectionReset), true)]
#[case::end_of_the_stream(io_error(std::io::ErrorKind::UnexpectedEof), true)]
#[case::unreachable_host(io_error(std::io::ErrorKind::HostUnreachable), true)]
#[case::late(io_error(std::io::ErrorKind::TimedOut), false)]
#[case::error_reply(
    redis::RedisError::from((redis::ErrorKind::AuthenticationFailed, "refused")),
    false
)]
fn a_connection_is_lost_when_its_socket_failed_and_not_when_the_server_was_late_or_refused(
    #[case] error: redis::RedisError,
    #[case] lost: bool,
) {
    assert_eq!(is_lost(&error), lost);
}

fn io_error(kind: std::io::ErrorKind) -> redis::RedisError {
    redis::RedisError::from(std::io::Error::from(kind))
}

#[test]
fn the_script_reply_is_the_count_and_the_time_left() {
    assert_eq!(
        window_of((3, 1500)),
        Window {
            count: 3,
            expires_in: Duration::from_millis(1500)
        }
    );
    assert_eq!(
        window_of((-1, -1)),
        Window {
            count: 0,
            expires_in: Duration::ZERO
        }
    );
}

#[test]
fn a_url_that_names_no_server_is_refused() {
    assert_eq!(
        ValkeyStore::new(settings("http://valkey")).unwrap_err(),
        InvalidValkeyUrl::Scheme
    );
}

#[test]
fn the_debug_text_hides_the_credentials() {
    let text = format!("{:?}", settings("redis://app:hunter2@127.0.0.1:1/0"));
    let store = ValkeyStore::new(settings("redis://app:hunter2@127.0.0.1:1/0")).unwrap();

    assert!(!text.contains("hunter2"));
    assert!(!format!("{store:?}").contains("hunter2"));
    assert_eq!(
        text,
        "ValkeySettings { connect_timeout: 200ms, command_timeout: 200ms, retry_after: 3s, .. }"
    );
    let shown = format!("{store:?}");
    assert!(
        shown.starts_with("ValkeyStore { endpoint: Direct("),
        "{shown}"
    );
    assert!(shown.ends_with(", .. }"), "{shown}");
}

#[tokio::test]
async fn every_operation_of_an_unreachable_store_is_unavailable_with_the_retry_hint() {
    let store = ValkeyStore::new(settings("redis://127.0.0.1:1/0")).unwrap();
    let unavailable = KeyValueError::Unavailable {
        retry_after: RETRY_AFTER,
    };
    let ttl = Duration::from_secs(60);

    assert_eq!(store.get("k").await, Err(unavailable));
    assert_eq!(store.expires_in("k").await, Err(unavailable));
    assert_eq!(store.set("k", "v", ttl).await, Err(unavailable));
    assert_eq!(store.set_if_absent("k", "v", ttl).await, Err(unavailable));
    assert_eq!(
        store.increment_with_window("k", ttl).await,
        Err(unavailable)
    );
    assert_eq!(store.get_and_delete("k").await, Err(unavailable));
    assert_eq!(store.delete("k").await, Err(unavailable));
    assert_eq!(
        store.delete_many(&["k".to_owned(), "l".to_owned()]).await,
        Err(unavailable)
    );
}

#[tokio::test]
async fn deleting_no_keys_needs_no_round_trip() {
    let store = ValkeyStore::new(settings("redis://127.0.0.1:1/0")).unwrap();

    assert_eq!(store.delete_many(&[]).await, Ok(0));
}

#[tokio::test]
async fn forgetting_a_generation_that_is_not_cached_changes_nothing() {
    let store = ValkeyStore::new(settings("redis://127.0.0.1:1")).unwrap();

    store.forget(99).await;

    assert!(store.slot.lock().await.connection.is_none());
}

#[test]
fn a_negative_answer_of_pttl_is_no_time_left_to_report() {
    assert_eq!(left_of(1_500), Some(Duration::from_millis(1_500)));
    assert_eq!(left_of(0), Some(Duration::ZERO));
    assert_eq!(left_of(-1), None);
    assert_eq!(left_of(-2), None);
}

/// The log lines that `call` writes on a runtime whose clock moves only while it waits.
fn logged(call: impl Future<Output = ()>) -> Vec<serde_json::Value> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap();
    capture(|| runtime.block_on(call))
}

/// A call of one type for every outcome: the coverage of `within` counts per type of call.
type Answer = Pin<Box<dyn Future<Output = redis::RedisResult<()>>>>;

#[test]
fn a_call_that_outlasts_its_limit_is_logged_as_a_timeout_without_a_kind() {
    let lines = logged(async {
        let limit = Duration::from_millis(250);
        let silent: Answer = Box::pin(std::future::pending());
        let answered = within(&NoMetrics, "command", limit, silent);
        let failure = answered.await.unwrap_err();
        assert!(failure.error.is_none());
        failure.report(&NoMetrics);
    });

    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["level"], "WARN");
    assert_eq!(lines[0]["message"], "valkey call failed");
    assert_eq!(lines[0]["stage"], "command");
    assert_eq!(lines[0]["reason"], "timeout");
    assert_eq!(lines[0]["elapsed_ms"], 250);
    assert!(lines[0].get("error_kind").is_none());
}

#[rstest]
#[case(
    redis::RedisError::from((redis::ErrorKind::AuthenticationFailed, "app:hunter2@valkey")),
    "error",
    "AuthenticationFailed"
)]
#[case(
    redis::RedisError::from(std::io::Error::new(std::io::ErrorKind::TimedOut, "hunter2")),
    "timeout",
    "Io"
)]
fn an_error_of_the_client_is_logged_as_its_kind_and_never_its_text(
    #[case] error: redis::RedisError,
    #[case] reason: &str,
    #[case] kind: &str,
) {
    let lines = logged(async {
        let failed: Answer = Box::pin(std::future::ready(Err(error)));
        within(&NoMetrics, "ping", RETRY_AFTER, failed)
            .await
            .unwrap_err()
            .report(&NoMetrics);
    });

    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["stage"], "ping");
    assert_eq!(lines[0]["reason"], reason);
    assert_eq!(lines[0]["error_kind"], kind);
    assert_eq!(lines[0]["elapsed_ms"], 0);
    assert!(!lines[0].to_string().contains("hunter2"));
}

#[test]
fn a_call_that_answers_is_not_logged() {
    let lines = logged(async {
        let answered: Answer = Box::pin(std::future::ready(Ok(())));
        assert!(
            within(&NoMetrics, "command", RETRY_AFTER, answered)
                .await
                .is_ok()
        );
    });

    assert_eq!(lines, Vec::<serde_json::Value>::new());
}

#[test]
fn a_refused_connection_is_logged_at_the_connect_stage_without_the_url() {
    let lines = logged(async {
        let url = "redis://app:hunter2@127.0.0.1:1/0";
        let store = ValkeyStore::new(settings(url)).unwrap();
        assert!(store.get("secret-key").await.is_err());
    });

    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["stage"], "connect");
    assert_eq!(lines[0]["reason"], "error");
    assert_eq!(lines[0]["error_kind"], "Io");
    let line = lines[0].to_string();
    for hidden in ["hunter2", "127.0.0.1", "secret-key"] {
        assert!(!line.contains(hidden), "{line}");
    }
}

/// Until when a server is frozen: it reads the commands and answers them after that moment.
type Frozen = Arc<Mutex<Instant>>;

fn frozen_for(time: Duration) -> Frozen {
    Arc::new(Mutex::new(after(time)))
}

/// The moment `time` from now.
fn after(time: Duration) -> Instant {
    Instant::now().checked_add(time).unwrap()
}

/// Longer than any test waits.
const FOR_GOOD: Duration = Duration::from_hours(1);

/// Answers `+OK` to each command of the connection, once the server is not frozen.
async fn answer(mut stream: tokio::net::TcpStream, frozen: Frozen) {
    let mut chunk = [0_u8; 4096];
    while let Ok(read @ 1..) = stream.read(&mut chunk).await {
        // A command is an array of bulk strings, which starts with `*`.
        let commands = chunk.iter().take(read).filter(|byte| **byte == b'*');
        let text = "+OK\r\n".repeat(commands.count());
        let until = *frozen.lock().unwrap();
        tokio::time::sleep_until(until).await;
        stream.write_all(text.as_bytes()).await.unwrap();
    }
}

/// A server that answers when it is not `frozen`.
#[expect(
    clippy::disallowed_methods,
    reason = "a server that freezes on purpose needs a listener of its own"
)]
async fn server(frozen: Frozen) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        while let Ok((stream, _peer)) = listener.accept().await {
            tokio::spawn(answer(stream, Arc::clone(&frozen)));
        }
    });
    address
}

/// The log lines that `call` writes on a runtime with the clock of the host, which a server needs.
fn logged_live(call: impl Future<Output = ()>) -> Vec<serde_json::Value> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    capture(|| runtime.block_on(call))
}

#[test]
fn a_failed_ping_is_logged_when_the_caller_is_cancelled_during_the_reconnect() {
    let lines = logged_live(async {
        let frozen = frozen_for(Duration::ZERO);
        let address = server(Arc::clone(&frozen)).await;
        let store = ValkeyStore::new(ValkeySettings {
            connect_timeout: Duration::from_mins(1),
            ..settings(&format!("redis://{address}/0"))
        })
        .unwrap();
        assert!(store.get("k").await.is_ok());
        tokio::time::sleep(IDLE_PROBE.saturating_add(Duration::from_millis(50))).await;
        *frozen.lock().unwrap() = after(FOR_GOOD);

        // The PING has 200 milliseconds; the caller goes away while the new connection opens.
        let cancelled = tokio::time::timeout(Duration::from_millis(500), store.get("k")).await;

        assert!(cancelled.is_err());
        assert!(store.slot.try_lock().is_ok());
    });

    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0]["stage"], "ping");
    assert_eq!(lines[0]["reason"], "timeout");
}

#[test]
fn a_second_attempt_through_sentinel_is_one_fixed_line_before_the_failure() {
    let lines = logged_live(async {
        let address = server(frozen_for(FOR_GOOD)).await;
        let store = ValkeyStore::new(ValkeySettings {
            connect_timeout: Duration::from_millis(1500),
            ..settings(&format!("redis+sentinel://app:hunter2@{address}/valkey"))
        })
        .unwrap();
        assert!(store.get("k").await.is_err());
    });

    let messages: Vec<_> = lines.iter().map(|line| &line["message"]).collect();
    assert_eq!(
        messages,
        ["valkey is asked a second time", "valkey call failed"]
    );
    assert_eq!(lines[0]["level"], "INFO");
    assert_eq!(lines[0]["stage"], "connect");
    for hidden in ["hunter2", "127.0.0.1"] {
        assert!(!lines[0].to_string().contains(hidden), "{}", lines[0]);
    }
}

/// The samples of the calls to Valkey that are not zero.
fn counted(metrics: &PrometheusMetrics) -> Vec<String> {
    let text = metrics.render();
    text.lines()
        .filter(|line| line.starts_with("user_service_valkey_call_failures_total{"))
        .filter(|line| !line.ends_with(" 0"))
        .map(str::to_owned)
        .collect()
}

/// A store with a connection that is open and in use, to a server that freezes for `freeze` once
/// the connection has been idle for `idle`.
async fn frozen_store(
    command_timeout: Duration,
    idle: Duration,
    freeze: Duration,
) -> (ValkeyStore, Arc<PrometheusMetrics>) {
    let metrics = Arc::new(PrometheusMetrics::new());
    let frozen = frozen_for(Duration::ZERO);
    let address = server(Arc::clone(&frozen)).await;
    let store = ValkeyStore::new(ValkeySettings {
        connect_timeout: Duration::from_millis(1500),
        command_timeout,
        ..settings(&format!("redis://{address}/0"))
    })
    .unwrap()
    .with_metrics(Arc::<PrometheusMetrics>::clone(&metrics));
    assert!(store.get("k").await.is_ok());
    tokio::time::sleep(idle).await;
    *frozen.lock().unwrap() = after(freeze);
    (store, metrics)
}

/// The limits are the default and the one of production (`values-prod.yaml`).
#[rstest]
#[case(250, false, &["user_service_valkey_call_failures_total{stage=\"command\",reason=\"timeout\"} 1"])]
#[case(400, true, &[])]
#[tokio::test]
async fn an_answer_after_300_milliseconds_needs_the_limit_of_production(
    #[case] limit: u64,
    #[case] answered: bool,
    #[case] failures: &[&str],
) {
    let freeze = Duration::from_millis(300);
    let (store, metrics) = frozen_store(Duration::from_millis(limit), Duration::ZERO, freeze).await;

    assert_eq!(store.get("k").await.is_ok(), answered);

    assert_eq!(counted(&metrics), failures);
    let slow = "duration_seconds_bucket{stage=\"command\",le=\"0.25\"} 1\n";
    assert!(metrics.render().contains(slow), "{}", metrics.render());
    let all = format!(
        "duration_seconds_count{{stage=\"command\"}} {}\n",
        if answered { 2 } else { 1 }
    );
    assert!(metrics.render().contains(&all), "{}", metrics.render());
}

#[tokio::test]
async fn a_failed_ping_that_a_new_connection_makes_good_fails_no_caller() {
    let idle = IDLE_PROBE.saturating_add(Duration::from_millis(50));
    let freeze = Duration::from_millis(700);
    let (store, metrics) = frozen_store(Duration::from_millis(200), idle, freeze).await;

    assert!(store.get("k").await.is_ok());

    assert_eq!(
        counted(&metrics),
        ["user_service_valkey_call_failures_total{stage=\"ping\",reason=\"timeout\"} 1"]
    );
}

#[tokio::test]
async fn the_metrics_of_a_failure_hold_only_the_fixed_words() {
    let metrics = Arc::new(PrometheusMetrics::new());
    declare_metrics(&metrics);
    let store = ValkeyStore::new(settings("redis://app:hunter2@127.0.0.1:1/0"))
        .unwrap()
        .with_metrics(Arc::<PrometheusMetrics>::clone(&metrics));

    assert!(store.get("secret-key").await.is_err());

    let text = metrics.render();
    let series: Vec<_> = text
        .lines()
        .filter_map(|line| line.strip_prefix("user_service_valkey_call_failures_total"))
        .collect();
    assert_eq!(
        series,
        [
            "{stage=\"command\",reason=\"error\"} 0",
            "{stage=\"command\",reason=\"timeout\"} 0",
            "{stage=\"connect\",reason=\"error\"} 1",
            "{stage=\"connect\",reason=\"timeout\"} 0",
            "{stage=\"ping\",reason=\"error\"} 0",
            "{stage=\"ping\",reason=\"timeout\"} 0",
        ]
    );
    for hidden in ["hunter2", "127.0.0.1", "secret-key"] {
        assert!(!text.contains(hidden), "{text}");
    }
}
