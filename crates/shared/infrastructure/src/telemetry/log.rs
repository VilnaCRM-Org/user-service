//! The JSON log format: one line per event with the fields flattened into the line, the open
//! spans, the `trace_id` of the request and every sensitive value scrubbed (FR-19).
//!
//! Span fields must be formatted as JSON (`tracing_subscriber::fmt::format::JsonFields`), which
//! the format parses back to scrub and to place them in the line.

use std::fmt;

use serde_json::{Map, Value};
use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::fmt::format::{FormatEvent, FormatFields, Writer};
use tracing_subscriber::fmt::time::{FormatTime as _, SystemTime};
use tracing_subscriber::fmt::{FmtContext, FormattedFields};
use tracing_subscriber::registry::{LookupSpan, SpanRef};

use super::audit::AUDIT_TARGET;
use super::scrub::{scrub_map, scrub_value};

/// The field of a span that carries the trace id of the request.
pub const TRACE_ID_FIELD: &str = "trace_id";

/// Value of `channel` on the lines of the audit channel.
pub const AUDIT_CHANNEL: &str = "auth_audit";

/// Writes every event as one scrubbed JSON line.
#[derive(Debug, Clone, Copy, Default)]
pub struct JsonLines;

#[derive(Default)]
struct Fields(Map<String, Value>);

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.insert(field.name().to_owned(), Value::from(value));
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.0.insert(field.name().to_owned(), Value::from(value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.0.insert(field.name().to_owned(), Value::from(value));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.0.insert(field.name().to_owned(), Value::from(value));
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.0.insert(field.name().to_owned(), Value::from(value));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.0
            .insert(field.name().to_owned(), Value::from(format!("{value:?}")));
    }
}

impl<S, N> FormatEvent<S, N> for JsonLines
where
    S: Subscriber + for<'lookup> LookupSpan<'lookup>,
    N: for<'writer> FormatFields<'writer> + 'static,
{
    fn format_event(
        &self,
        context: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let mut line = Map::new();
        line.insert("timestamp".to_owned(), Value::from(timestamp()));
        line.insert(
            "level".to_owned(),
            Value::from(event.metadata().level().as_str()),
        );
        let mut fields = Fields::default();
        event.record(&mut fields);
        line.extend(scrub_map(fields.0));
        line.insert("target".to_owned(), Value::from(event.metadata().target()));
        if event.metadata().target() == AUDIT_TARGET {
            line.insert("channel".to_owned(), Value::from(AUDIT_CHANNEL));
        }
        let spans = open_spans(context);
        if let Some(trace_id) = spans.iter().rev().find_map(|span| span.get(TRACE_ID_FIELD)) {
            line.insert(TRACE_ID_FIELD.to_owned(), trace_id.clone());
        }
        if let Some(innermost) = spans.last() {
            line.insert("span".to_owned(), Value::Object(innermost.clone()));
        }
        line.insert(
            "spans".to_owned(),
            Value::Array(spans.into_iter().map(Value::Object).collect()),
        );
        writeln!(writer, "{}", Value::Object(line))
    }
}

/// The open spans of the event, outermost first, each as its scrubbed fields and its `name`.
fn open_spans<S, N>(context: &FmtContext<'_, S, N>) -> Vec<Map<String, Value>>
where
    S: Subscriber + for<'lookup> LookupSpan<'lookup>,
    N: for<'writer> FormatFields<'writer> + 'static,
{
    let Some(scope) = context.event_scope() else {
        return Vec::new();
    };
    scope
        .from_root()
        .map(|span| {
            let mut members = span_fields::<N, S>(&span);
            members.insert("name".to_owned(), scrub_value(Value::from(span.name())));
            members
        })
        .collect()
}

/// The scrubbed fields that the field formatter wrote for `span`.
fn span_fields<N, S>(span: &SpanRef<'_, S>) -> Map<String, Value>
where
    S: for<'lookup> LookupSpan<'lookup>,
    N: for<'writer> FormatFields<'writer> + 'static,
{
    span.extensions()
        .get::<FormattedFields<N>>()
        .and_then(|formatted| serde_json::from_str::<Map<String, Value>>(formatted).ok())
        .map_or_default(scrub_map)
}

fn timestamp() -> String {
    let mut text = String::new();
    SystemTime
        .format_time(&mut Writer::new(&mut text))
        .map_or_else(|_error| String::new(), |()| text)
}

#[cfg(test)]
pub(crate) mod tests;
