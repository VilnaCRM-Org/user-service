use std::time::Duration;

use shared_domain::port::flags::FlagEvaluator as _;
use shared_infrastructure::flags::{FlagsSettings, OfrepFlags};
use test_support::log::LogRecorder;
use tokio::io::AsyncReadExt as _;
use tokio::net::TcpListener;
use tokio::time::Instant;

use super::support::flags_url;

const TIMEOUT: Duration = Duration::from_millis(200);

fn settings(url: String) -> FlagsSettings {
    FlagsSettings {
        ofrep_url: Some(url),
        timeout: TIMEOUT,
    }
}

/// The relay of the stack, with the time it needs for its first answer on a busy machine. An
/// evaluation that runs into the timeout takes the default, which would hide what the relay said.
fn stack() -> FlagsSettings {
    FlagsSettings {
        ofrep_url: Some(flags_url()),
        timeout: Duration::from_secs(10),
    }
}

#[tokio::test]
async fn the_value_of_the_relay_wins_over_the_default() {
    let flags = OfrepFlags::new(&stack()).await;

    // `local-smoke` is off at the relay (scripts/compose/goff/flags.yaml): a default of `true`
    // is only replaced when the relay really answered.
    assert!(!flags.evaluate("local-smoke", true).await);
}

#[tokio::test]
async fn an_unknown_flag_takes_the_default() {
    let flags = OfrepFlags::new(&stack()).await;

    assert!(flags.evaluate("no-such-flag", true).await);
    assert!(!flags.evaluate("no-such-flag", false).await);
}

#[expect(
    clippy::disallowed_methods,
    reason = "a relay that accepts and never answers needs a listener of its own"
)]
async fn silent_relay() -> (String, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    (url, listener)
}

#[tokio::test]
async fn a_relay_slower_than_the_timeout_gives_the_default_in_time() {
    let (url, listener) = silent_relay().await;
    let holder = tokio::spawn(async move {
        let (mut stream, _peer) = listener.accept().await.unwrap();
        let mut buffer = [0_u8; 1024];
        // Read the request and keep the connection open without an answer.
        let _read = stream.read(&mut buffer).await;
        tokio::time::sleep(Duration::from_secs(5)).await;
    });
    let flags = OfrepFlags::new(&settings(url)).await;

    let started = Instant::now();
    let value = flags.evaluate("local-smoke", true).await;

    assert!(value);
    assert!(started.elapsed() < Duration::from_secs(2));
    holder.abort();
}

#[tokio::test]
async fn without_a_relay_every_flag_takes_its_default() {
    let flags = OfrepFlags::new(&FlagsSettings {
        ofrep_url: None,
        timeout: TIMEOUT,
    })
    .await;

    assert!(flags.evaluate("any", true).await);
    assert!(!flags.evaluate("any", false).await);
}

#[tokio::test]
async fn a_relay_that_is_down_gives_the_default_without_an_error() {
    let flags = OfrepFlags::new(&settings("http://127.0.0.1:1/".to_owned())).await;

    assert!(flags.evaluate("any", true).await);
    assert!(!flags.evaluate("any", false).await);
}

#[tokio::test]
async fn a_relay_url_the_provider_rejects_is_treated_as_no_relay() {
    let (recorder, _guard) = LogRecorder::install();
    let flags = OfrepFlags::new(&settings("ftp://flags".to_owned())).await;

    assert!(flags.evaluate("any", true).await);
    let lines: Vec<_> = recorder
        .lines()
        .into_iter()
        .filter(|line| line.target.starts_with("shared_infrastructure"))
        .collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::WARN);
    assert_eq!(
        lines[0].message,
        "feature-flag relay unusable, every flag takes its default"
    );
    assert!(
        lines[0]
            .field("error")
            .is_some_and(|error| !error.is_empty())
    );
}
