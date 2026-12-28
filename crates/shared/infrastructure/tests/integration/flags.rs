//! The OFREP flag evaluator against a stub relay on a local socket.

use std::time::Duration;

use shared_domain::port::flags::FlagEvaluator as _;
use shared_infrastructure::flags::{FlagsSettings, OfrepFeatureFlags};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

/// Answers every request with `status` and `body` after `delay`; returns the base URL.
#[expect(
    clippy::disallowed_methods,
    reason = "the stub relay is the server that the subject talks to"
)]
async fn relay(status: &'static str, body: &'static str, delay: Duration) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        loop {
            let (mut stream, _peer) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let mut request = [0_u8; 4096];
                let _read = stream.read(&mut request).await.unwrap();
                tokio::time::sleep(delay).await;
                let response = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\n\
                     content-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _written = stream.write_all(response.as_bytes()).await;
            });
        }
    });
    url
}

async fn flags(url: String) -> OfrepFeatureFlags {
    OfrepFeatureFlags::new(&FlagsSettings {
        ofrep_url: Some(url),
        timeout: Duration::from_millis(500),
        targeting_key: "orders".to_owned(),
    })
    .await
}

const ON: &str = r#"{"key":"example","value":true,"reason":"STATIC","variant":"on"}"#;
const OFF: &str = r#"{"key":"example","value":false,"reason":"STATIC","variant":"off"}"#;

#[tokio::test]
async fn the_answer_of_the_relay_decides() {
    let on = flags(relay("200 OK", ON, Duration::ZERO).await).await;
    let off = flags(relay("200 OK", OFF, Duration::ZERO).await).await;

    assert!(on.evaluate("example", false).await);
    assert!(!off.evaluate("example", true).await);
}

#[tokio::test]
async fn a_service_without_a_relay_gives_every_flag_its_default() {
    let flags = OfrepFeatureFlags::new(&FlagsSettings {
        ofrep_url: None,
        timeout: Duration::from_millis(500),
        targeting_key: "orders".to_owned(),
    })
    .await;

    assert!(flags.evaluate("example", true).await);
    assert!(!flags.evaluate("example", false).await);
}

#[tokio::test]
async fn a_relay_that_fails_or_answers_late_leaves_the_default() {
    let failing = flags(relay("500 Internal Server Error", "{}", Duration::ZERO).await).await;
    let slow = flags(relay("200 OK", ON, Duration::from_secs(5)).await).await;

    assert!(!failing.evaluate("example", false).await);
    assert!(failing.evaluate("example", true).await);
    assert!(!slow.evaluate("example", false).await);
}

/// A relay that answers `ON` once and hands over the request it read.
#[expect(
    clippy::disallowed_methods,
    reason = "the stub relay is the server that the subject talks to"
)]
async fn capturing_relay() -> (String, mpsc::UnboundedReceiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (seen, requests) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let (mut stream, _peer) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !String::from_utf8_lossy(&request).contains("targetingKey") {
                let mut part = [0_u8; 4096];
                let read = stream.read(&mut part).await.unwrap();
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&part[..read]);
            }
            seen.send(String::from_utf8_lossy(&request).into_owned())
                .unwrap();
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\
                 content-length: {}\r\nconnection: close\r\n\r\n{ON}",
                ON.len()
            );
            let _written = stream.write_all(response.as_bytes()).await;
        }
    });
    (url, requests)
}

/// The next request the relay read; one that never comes fails the test.
async fn next(requests: &mut mpsc::UnboundedReceiver<String>) -> String {
    tokio::time::timeout(Duration::from_secs(5), requests.recv())
        .await
        .expect("the relay must be asked")
        .unwrap()
}

/// A percentage rule needs a key to place the caller, or the relay answers 400.
#[tokio::test]
async fn an_evaluation_names_who_it_is_for() {
    let (url, mut requests) = capturing_relay().await;
    let flags = flags(url).await;

    assert!(flags.evaluate("example", false).await);
    let by_default = next(&mut requests).await;
    assert!(flags.evaluate_for("example", "customer-7", false).await);
    let given = next(&mut requests).await;

    assert!(
        by_default.contains(r#""targetingKey":"orders""#),
        "{by_default}"
    );
    assert!(given.contains(r#""targetingKey":"customer-7""#), "{given}");
}
