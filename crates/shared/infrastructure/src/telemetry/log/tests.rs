use std::io::Write;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::Value;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::fmt::format::JsonFields;

use super::JsonLines;

#[derive(Clone, Default)]
struct Buffer(Arc<Mutex<Vec<u8>>>);

impl Write for Buffer {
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

impl<'writer> MakeWriter<'writer> for Buffer {
    type Writer = Self;

    fn make_writer(&'writer self) -> Self::Writer {
        self.clone()
    }
}

/// The JSON lines that `emit` writes under the log format.
pub(crate) fn capture(emit: impl FnOnce()) -> Vec<Value> {
    let buffer = Buffer::default();
    let subscriber = tracing_subscriber::fmt()
        .event_format(JsonLines)
        .fmt_fields(JsonFields::new())
        .with_writer(buffer.clone())
        .finish();
    tracing::subscriber::with_default(subscriber, emit);
    let bytes = buffer
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    String::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn writes_one_json_line_per_event_with_the_fields_flattened() {
    let lines = capture(|| {
        tracing::info!(
            user_count = 3_u64,
            ratio = 0.5,
            ok = true,
            delta = -2_i64,
            "hello"
        );
    });

    assert_eq!(lines.len(), 1);
    let line = &lines[0];
    assert_eq!(line["level"], "INFO");
    assert_eq!(line["message"], "hello");
    assert_eq!(line["user_count"], 3);
    assert_eq!(line["ratio"], 0.5);
    assert_eq!(line["ok"], true);
    assert_eq!(line["delta"], -2);
    assert!(line["target"].as_str().unwrap().contains("telemetry::log"));
    assert!(line["timestamp"].as_str().unwrap().contains('T'));
    assert_eq!(line["spans"], serde_json::json!([]));
    assert!(line.get("span").is_none());
    assert!(line.get("channel").is_none());
    assert!(line.get("trace_id").is_none());
}

#[test]
fn scrubs_the_sensitive_fields_and_the_addresses_in_messages() {
    let lines = capture(|| {
        tracing::warn!(
            email = "a@b.co",
            password = "hunter2",
            token = "t",
            code = "123456",
            secret = "s",
            authorization = "Bearer x",
            http.response.status_code = 401_u16,
            "failed for john@example.com",
        );
    });

    let line = &lines[0];
    for key in [
        "email",
        "password",
        "token",
        "code",
        "secret",
        "authorization",
    ] {
        assert_eq!(line[key], "[REDACTED]", "{key}");
    }
    assert_eq!(line["http.response.status_code"], 401);
    assert_eq!(line["message"], "failed for [REDACTED]");
    assert!(!line.to_string().contains("hunter2"));
}

#[test]
fn describes_the_open_spans_and_takes_the_trace_id_from_them() {
    let lines = capture(|| {
        let request = tracing::info_span!(
            "http.request",
            request_id = "r-1",
            trace_id = "0af7651916cd43dd8448eb211c80319c",
            token = "leak",
        );
        let _request = request.enter();
        let inner = tracing::info_span!("db.query", table = "users");
        let _inner = inner.enter();
        tracing::info!("inside");
    });

    let line = &lines[0];
    assert_eq!(line["trace_id"], "0af7651916cd43dd8448eb211c80319c");
    assert_eq!(line["span"]["name"], "db.query");
    assert_eq!(line["span"]["table"], "users");
    assert_eq!(line["spans"][0]["name"], "http.request");
    assert_eq!(line["spans"][0]["request_id"], "r-1");
    assert_eq!(line["spans"][0]["token"], "[REDACTED]");
    assert_eq!(line["spans"][1]["name"], "db.query");
}

#[test]
fn an_inner_span_may_override_the_trace_id_and_a_span_without_one_is_skipped() {
    let lines = capture(|| {
        let outer = tracing::info_span!("outer", trace_id = "outer-id");
        let _outer = outer.enter();
        let plain = tracing::info_span!("plain");
        let _plain = plain.enter();
        tracing::info!("x");
    });

    assert_eq!(lines[0]["trace_id"], "outer-id");
}

#[test]
fn a_debug_value_is_written_as_text() {
    let lines = capture(|| {
        tracing::info!(shape = ?(1, 2), "debug");
    });

    assert_eq!(lines[0]["shape"], "(1, 2)");
}
