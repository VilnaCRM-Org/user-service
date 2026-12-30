use std::future::{Ready, pending, ready};
use std::io::Write;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use shared_domain::breaker::OPEN_DURATION;
use shared_domain::port::kv::KeyValueError;
use tokio::time::{Instant, timeout};

use super::super::doubles::{COMMAND, CONNECT, LOST, Pair};
use super::Refused;

const OPEN: &str = "user_service_valkey_breaker_open";
const OPENED: &str = "user_service_valkey_breaker_opened_total";
const FAILURES: &str = "user_service_rate_limit_store_failures_total";

fn working() -> Ready<Result<u8, KeyValueError>> {
    ready(Ok(7))
}

#[tokio::test(start_paused = true)]
async fn an_answer_comes_through_and_nothing_is_recorded() {
    let pair = Pair::new();

    assert_eq!(pair.guard.call(working()).await, Ok(7));

    assert_eq!(pair.sample(OPEN), "0");
    assert_eq!(pair.sample(OPENED), "0");
    assert_eq!(pair.sample(FAILURES), "0");
}

#[tokio::test(start_paused = true)]
async fn five_failures_open_the_breaker_and_each_of_them_is_counted() {
    let pair = Pair::new();

    pair.open().await;

    assert_eq!(pair.guard.call(working()).await, Err(Refused::Skipped));
    assert_eq!(pair.sample(OPEN), "1");
    assert_eq!(pair.sample(OPENED), "1");
    assert_eq!(pair.sample(FAILURES), "5");
}

#[tokio::test(start_paused = true)]
async fn the_probe_after_five_seconds_closes_the_breaker() {
    let pair = Pair::new();
    pair.open().await;
    pair.guard.served();
    tokio::time::advance(OPEN_DURATION).await;

    assert_eq!(pair.guard.call(working()).await, Ok(7));

    assert_eq!(pair.sample(OPEN), "0");
    assert_eq!(pair.guard.call(working()).await, Ok(7));
}

#[tokio::test(start_paused = true)]
async fn a_probe_that_fails_keeps_the_gauge_and_does_not_count_a_second_opening() {
    let pair = Pair::new();
    pair.open().await;
    tokio::time::advance(OPEN_DURATION).await;

    let probe = pair.guard.call(pending::<Result<u8, _>>()).await;

    assert_eq!(probe, Err(Refused::Failed));
    assert_eq!(pair.guard.call(working()).await, Err(Refused::Skipped));
    assert_eq!(pair.sample(OPEN), "1");
    assert_eq!(pair.sample(OPENED), "1");
    assert_eq!(pair.sample(FAILURES), "6");
}

#[tokio::test(start_paused = true)]
async fn a_call_that_never_ends_is_given_up_after_a_ping_a_connection_and_a_command() {
    let pair = Pair::new();
    let started = Instant::now();

    let answer = pair.guard.call(pending::<Result<u8, _>>()).await;

    assert_eq!(answer, Err(Refused::Failed));
    assert_eq!(
        started.elapsed(),
        CONNECT.saturating_add(COMMAND).saturating_add(COMMAND)
    );
}

#[tokio::test(start_paused = true)]
async fn a_failure_at_a_limit_is_a_timeout_and_a_fast_one_an_error() {
    let pair = Pair::new();

    assert_eq!(pair.guard.reason(Duration::from_millis(3)), "error");
    assert_eq!(pair.guard.reason(COMMAND), "timeout");
}

#[tokio::test(start_paused = true)]
async fn a_use_that_is_served_while_the_breaker_is_closed_is_not_part_of_an_outage() {
    let pair = Pair::new();

    pair.guard.served();
    pair.open().await;
    pair.guard.served();

    assert_eq!(pair.guard.state().outage.unwrap().served, 1);
}

#[tokio::test(start_paused = true)]
async fn a_caller_that_goes_away_after_the_time_of_a_command_is_a_failure() {
    let pair = Pair::new();

    for (wait, failures) in [(COMMAND / 2, "0"), (COMMAND, "1")] {
        timeout(wait, pair.guard.call(pending::<Result<u8, _>>()))
            .await
            .unwrap_err();
        assert_eq!(pair.sample(FAILURES), failures);
    }
}

#[tokio::test(start_paused = true)]
async fn two_servers_have_a_breaker_each_and_one_gauge() {
    let pair = Pair::new();
    let other = pair.guard.for_another_server();
    pair.open().await;

    assert_eq!(other.call(working()).await, Ok(7));
    assert_eq!(pair.guard.call(working()).await, Err(Refused::Skipped));
    assert_eq!(pair.sample(OPEN), "1");

    for _ in 0..5 {
        other.call(ready(Err::<u8, _>(LOST))).await.unwrap_err();
    }
    tokio::time::advance(OPEN_DURATION).await;
    pair.guard.call(working()).await.unwrap();
    assert_eq!(pair.sample(OPEN), "1", "the other one is still open");
    other.call(working()).await.unwrap();
    assert_eq!(pair.sample(OPEN), "0");
}

/// Keeps what is logged.
#[derive(Debug, Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test(start_paused = true)]
async fn an_outage_is_one_line_when_it_begins_and_one_when_it_ends() {
    let sink = Sink::default();
    let writer = sink.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .finish();
    let _logging = tracing::subscriber::set_default(subscriber);
    let pair = Pair::new();

    pair.open().await;
    pair.guard.served();
    tokio::time::advance(OPEN_DURATION).await;
    pair.guard.call(working()).await.unwrap();

    let text = String::from_utf8(sink.0.lock().unwrap().clone()).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let [opened, closed] = lines.as_slice() else {
        panic!("{text}");
    };
    for part in ["WARN", "breaker opened", "reason=\"error\"", "failures=5"] {
        assert!(opened.contains(part), "{opened}");
    }
    for part in ["INFO", "breaker closed", "seconds_open=5", "served=1"] {
        assert!(closed.contains(part), "{closed}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_call_that_decides_no_request_opens_the_breaker_and_is_not_counted_as_a_failed_use() {
    let pair = Pair::new();

    for _ in 0..5 {
        let lost = ready(Err::<u8, _>(LOST));
        pair.guard.call_aside(lost).await.unwrap_err();
    }

    assert_eq!(pair.sample(OPEN), "1");
    assert_eq!(pair.sample(FAILURES), "0");
}
