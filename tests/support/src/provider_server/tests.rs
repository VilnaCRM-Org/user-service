#![expect(
    clippy::disallowed_methods,
    reason = "the tests talk to a local socket and measure a real delay"
)]

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::time::Duration;

use super::{ProviderServer, Reply, decode};

/// Sends one request and returns the status and the body of the answer.
fn call(server: &ProviderServer, method: &str, target: &str, body: &str) -> (u16, String) {
    let host = server.base_url().trim_start_matches("http://").to_owned();
    let mut stream = TcpStream::connect(&host).unwrap();
    let request = format!(
        "{method} {target} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nX-Probe: yes\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let status = raw.split(' ').nth(1).unwrap().parse().unwrap();
    let body = raw.split("\r\n\r\n").nth(1).unwrap_or_default().to_owned();
    (status, body)
}

#[test]
fn scripted_replies_are_served_in_turn_and_the_last_one_sticks() {
    let server = ProviderServer::start();
    server.script_token(vec![
        Reply::json(500, "{}"),
        Reply::json(200, r#"{"ok":1}"#),
    ]);

    assert_eq!(call(&server, "POST", "/token", "a=1").0, 500);
    assert_eq!(
        call(&server, "POST", "/token", "a=1"),
        (200, r#"{"ok":1}"#.to_owned())
    );
    assert_eq!(call(&server, "POST", "/token", "a=1").0, 200);
}

#[test]
fn userinfo_and_emails_have_their_own_scripts_and_unknown_paths_are_404() {
    let server = ProviderServer::start();
    server.script_userinfo(vec![Reply::json(200, r#"{"id":1}"#)]);
    server.script_emails(vec![Reply::json(200, "[]")]);

    assert_eq!(call(&server, "GET", "/userinfo", "").1, r#"{"id":1}"#);
    assert_eq!(call(&server, "GET", "/emails", "").1, "[]");
    assert_eq!(call(&server, "GET", "/other", "").0, 404);
    assert_eq!(call(&ProviderServer::start(), "GET", "/token", "").0, 404);
}

#[test]
fn requests_are_recorded_with_their_headers_and_form() {
    let server = ProviderServer::start();
    server.script_token(vec![Reply::json(200, "{}")]);

    call(
        &server,
        "POST",
        "/token",
        "code=a%20b+c&grant_type=authorization_code",
    );
    call(&server, "GET", "/userinfo?x=1", "");

    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    let token = server.requests_to("/token");
    assert_eq!(token.len(), 1);
    assert_eq!(token[0].method, "POST");
    assert_eq!(token[0].header("x-probe"), Some("yes"));
    assert_eq!(token[0].header("missing"), None);
    assert_eq!(token[0].form("code").as_deref(), Some("a b c"));
    assert_eq!(token[0].form("absent"), None);
    assert_eq!(requests[1].query, "x=1");
}

#[test]
fn a_reply_can_be_delayed() {
    let server = ProviderServer::start();
    server.script_userinfo(vec![
        Reply::json(200, "{}").after(Duration::from_millis(50)),
    ]);
    let started = std::time::Instant::now();
    call(&server, "GET", "/userinfo", "");
    assert!(started.elapsed() >= Duration::from_millis(50));
}

#[test]
fn a_client_that_hangs_up_or_sends_garbage_does_not_stop_the_server() {
    let server = ProviderServer::start();
    let host = server.base_url().trim_start_matches("http://").to_owned();
    drop(TcpStream::connect(&host).unwrap());
    let mut garbage = TcpStream::connect(&host).unwrap();
    garbage.write_all(b"\r\n").unwrap();
    drop(garbage);
    let mut partial = TcpStream::connect(&host).unwrap();
    partial
        .write_all(b"GET /userinfo HTTP/1.1\r\nbroken header\r\n\r\n")
        .unwrap();
    drop(partial);
    server.script_userinfo(vec![Reply::json(200, "{}")]);

    assert_eq!(call(&server, "GET", "/userinfo", "").0, 200);
}

#[test]
fn decoding_handles_percent_plus_and_garbage() {
    assert_eq!(decode("a%2Fb+c%zz%4"), "a/b c%zz%4");
}
