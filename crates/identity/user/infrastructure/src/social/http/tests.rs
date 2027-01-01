use std::time::Duration;

use oauth2::http;
use test_support::provider_server::{ProviderServer, Reply};

use super::{HttpBudget, ProviderHttp, ProviderHttpError};

fn budget(max_retries: u32) -> HttpBudget {
    HttpBudget {
        connect_timeout: Duration::from_millis(500),
        timeout: Duration::from_millis(400),
        max_retries,
        retry_base_delay: Duration::from_millis(1),
    }
}

/// The longest a call of these tests may take. The provider server repeats its last reply for ever, so a
/// retry rule without a bound would loop until the test runner gave up; this turns it into a failure.
const CALL_LIMIT: Duration = Duration::from_secs(3);

/// Reads the document at `url`, failing the test when the call is still repeating after
/// [`CALL_LIMIT`].
async fn bounded_get(
    http: &ProviderHttp,
    url: &str,
    bearer: Option<&str>,
) -> Result<serde_json::Value, ProviderHttpError> {
    tokio::time::timeout(CALL_LIMIT, http.get_json(url, bearer))
        .await
        .expect("the call was repeated without a bound")
}

/// Sends `request`, failing the test when the call is still repeating after [`CALL_LIMIT`].
async fn bounded_send(
    http: &ProviderHttp,
    request: http::Request<Vec<u8>>,
) -> Result<http::Response<Vec<u8>>, ProviderHttpError> {
    tokio::time::timeout(CALL_LIMIT, http.send(request))
        .await
        .expect("the call was repeated without a bound")
}

fn client(max_retries: u32) -> ProviderHttp {
    ProviderHttp::new(budget(max_retries)).unwrap()
}

#[test]
fn the_default_budget_is_the_php_one() {
    let budget = HttpBudget::default();
    assert_eq!(budget.connect_timeout, Duration::from_millis(1500));
    assert_eq!(budget.timeout, Duration::from_millis(5000));
    assert_eq!(budget.max_retries, 1);
    assert_eq!(budget.retry_base_delay, Duration::from_secs(1));
}

#[test]
fn the_wait_doubles_and_stops_at_eight_seconds() {
    let http = ProviderHttp::new(HttpBudget::default()).unwrap();
    let waits: Vec<u64> = (0..6)
        .map(|retries| http.delay(retries).as_secs())
        .collect();
    assert_eq!(waits, [1, 2, 4, 8, 8, 8]);
    assert_eq!(http.delay(u32::MAX), Duration::from_secs(8));
}

#[tokio::test]
async fn a_document_is_read_with_the_token_the_accept_header_and_a_user_agent() {
    let server = ProviderServer::start();
    server.script_userinfo(vec![Reply::json(200, r#"{"id":1}"#)]);

    let document = bounded_get(
        &client(1),
        &format!("{}/userinfo", server.base_url()),
        Some("tok"),
    )
    .await
    .unwrap();

    assert_eq!(document["id"], 1);
    let request = &server.requests_to("/userinfo")[0];
    assert_eq!(request.header("authorization"), Some("Bearer tok"));
    assert_eq!(request.header("accept"), Some("application/json"));
    assert_eq!(request.header("user-agent"), Some("VilnaCRM-user-service"));
}

#[tokio::test]
async fn a_call_without_a_token_sends_no_authorization() {
    let server = ProviderServer::start();
    server.script_userinfo(vec![Reply::json(200, "{}")]);

    bounded_get(&client(0), &format!("{}/userinfo", server.base_url()), None)
        .await
        .unwrap();

    assert_eq!(
        server.requests_to("/userinfo")[0].header("authorization"),
        None
    );
}

#[tokio::test]
async fn a_server_error_is_repeated_up_to_the_retry_budget_and_then_reported() {
    let server = ProviderServer::start();
    // A fourth reply that succeeds is never reached: the budget of two repeats ends the loop.
    server.script_userinfo(vec![
        Reply::json(503, "{}"),
        Reply::json(503, "{}"),
        Reply::json(503, "{}"),
        Reply::json(200, r#"{"ok":true}"#),
    ]);

    let error = bounded_get(&client(2), &format!("{}/userinfo", server.base_url()), None)
        .await
        .unwrap_err();

    assert_eq!(error, ProviderHttpError::Status(503));
    assert_eq!(server.requests_to("/userinfo").len(), 3);
}

#[tokio::test]
async fn a_server_error_that_clears_is_not_seen() {
    let server = ProviderServer::start();
    server.script_userinfo(vec![
        Reply::json(500, "{}"),
        Reply::json(200, r#"{"ok":true}"#),
    ]);

    let document = bounded_get(&client(1), &format!("{}/userinfo", server.base_url()), None)
        .await
        .unwrap();

    assert_eq!(document["ok"], true);
    assert_eq!(server.requests_to("/userinfo").len(), 2);
}

#[tokio::test]
async fn a_client_error_is_not_repeated() {
    let server = ProviderServer::start();
    // A server error behind it would end the loop with another status if the 401 were repeated.
    server.script_userinfo(vec![
        Reply::json(401, r#"{"error":"bad_token"}"#),
        Reply::json(503, "{}"),
    ]);

    let error = bounded_get(&client(3), &format!("{}/userinfo", server.base_url()), None)
        .await
        .unwrap_err();

    assert_eq!(error, ProviderHttpError::Status(401));
    assert_eq!(server.requests_to("/userinfo").len(), 1);
}

#[tokio::test]
async fn an_answer_that_is_not_json_or_that_carries_an_error_is_unusable() {
    let server = ProviderServer::start();
    let http = client(0);
    for body in [
        "<html>",
        "",
        r#"{"error":{"message":"x"}}"#,
        r#"{"error":null}"#,
    ] {
        server.script_userinfo(vec![Reply::json(200, body)]);
        assert_eq!(
            bounded_get(&http, &format!("{}/userinfo", server.base_url()), None)
                .await
                .unwrap_err(),
            ProviderHttpError::Document,
            "{body}"
        );
    }
}

#[tokio::test]
async fn a_connection_that_cannot_be_made_is_repeated_then_reported_without_the_url() {
    let http = client(1);
    let error = bounded_get(&http, "http://127.0.0.1:1/userinfo?client_id=secret", None)
        .await
        .unwrap_err();

    assert_eq!(error, ProviderHttpError::Transport("connect".to_owned()));
    assert!(!error.to_string().contains("secret"));
    assert!(!error.to_string().contains("127.0.0.1"));
}

#[tokio::test]
async fn a_slow_provider_hits_the_total_timeout_and_is_not_repeated() {
    let server = ProviderServer::start();
    server.script_userinfo(vec![
        Reply::json(200, "{}").after(Duration::from_millis(1500)),
    ]);

    let error = bounded_get(&client(3), &format!("{}/userinfo", server.base_url()), None)
        .await
        .unwrap_err();

    assert_eq!(error, ProviderHttpError::Transport("timeout".to_owned()));
    assert_eq!(server.requests_to("/userinfo").len(), 1);
}

#[tokio::test]
async fn a_request_of_the_oauth2_crate_is_sent_and_whatever_the_status_is_returned() {
    let server = ProviderServer::start();
    server.script_token(vec![Reply::json(400, r#"{"error":"invalid_grant"}"#)]);
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("{}/token", server.base_url()))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(b"code=abc".to_vec())
        .unwrap();

    let response = bounded_send(&client(0), request).await.unwrap();

    assert_eq!(response.status(), 400);
    assert_eq!(response.body(), br#"{"error":"invalid_grant"}"#);
    assert_eq!(
        response.headers().get("content-type").unwrap(),
        "application/json"
    );
    assert_eq!(
        server.requests_to("/token")[0].form("code").as_deref(),
        Some("abc")
    );
}

#[tokio::test]
async fn a_request_that_is_not_a_url_is_refused_before_it_is_sent() {
    let request = http::Request::builder()
        .method("POST")
        .uri("/relative")
        .body(Vec::new())
        .unwrap();

    assert!(matches!(
        bounded_send(&client(0), request).await,
        Err(ProviderHttpError::Transport(_))
    ));
}

const CAP: usize = 1024 * 1024;

fn document_of(length: usize) -> String {
    let filler = length.saturating_sub(r#"{"pad":""}"#.len());
    format!(r#"{{"pad":"{}"}}"#, "a".repeat(filler))
}

#[tokio::test]
async fn a_document_of_exactly_one_mebibyte_is_read() {
    let server = ProviderServer::start();
    server.script_userinfo(vec![Reply::json(200, &document_of(CAP))]);

    let document = bounded_get(&client(0), &format!("{}/userinfo", server.base_url()), None)
        .await
        .unwrap();

    assert_eq!(document["pad"].as_str().map(str::len), Some(CAP - 10));
}

#[tokio::test]
async fn a_document_over_one_mebibyte_is_refused() {
    let server = ProviderServer::start();
    server.script_userinfo(vec![Reply::json(200, &document_of(CAP + 1))]);

    let error = bounded_get(&client(0), &format!("{}/userinfo", server.base_url()), None)
        .await
        .unwrap_err();

    assert_eq!(error, ProviderHttpError::Document);
}

#[tokio::test]
async fn an_answer_to_the_oauth2_crate_over_one_mebibyte_is_refused() {
    let server = ProviderServer::start();
    server.script_token(vec![Reply::json(200, &document_of(CAP + 1))]);
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("{}/token", server.base_url()))
        .body(b"code=abc".to_vec())
        .unwrap();

    let error = bounded_send(&client(0), request).await.unwrap_err();

    assert_eq!(error, ProviderHttpError::Document);
}

/// A server that streams a body without a length until the client hangs up.
#[expect(
    clippy::disallowed_methods,
    reason = "the server of a test provider is a local socket"
)]
fn endless_server() -> String {
    use std::io::{Read as _, Write as _};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let (mut stream, _peer) = listener.accept().unwrap();
        let mut head = [0_u8; 1024];
        drop(stream.read(&mut head));
        drop(stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n"));
        let chunk = vec![b'a'; 65_536];
        while stream.write_all(&chunk).is_ok() {}
    });
    format!("http://{address}/userinfo")
}

#[tokio::test]
async fn a_body_without_a_length_is_cut_off_at_one_mebibyte() {
    let url = endless_server();

    let error = bounded_get(&client(0), &url, None).await.unwrap_err();

    assert_eq!(error, ProviderHttpError::Document);
}
