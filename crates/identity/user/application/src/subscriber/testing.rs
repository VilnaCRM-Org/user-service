//! Doubles shared by the tests of the subscribers.

use serde_json::{Value, json};
use shared_application::consumer::ConsumedMessage;
use shared_domain::port::consumption::MessageKey;
use shared_domain::{Counter, Gauge, Histogram, Label, Metrics, Uuid};
use std::sync::Mutex;

pub(crate) const USER: &str = "8be90127-9840-4235-a6da-39b8debfb220";
pub(crate) const AVATAR: &str = "0123456789abcdef0123456789abcdef.webp";

/// A message of `event_type` with `data`.
pub(crate) fn message(event_type: &str, data: &Value) -> ConsumedMessage {
    let id = Uuid::parse("0d1c0a52-4d0f-4d4e-9c62-4e9f1f6c1b11").unwrap();
    ConsumedMessage {
        key: MessageKey {
            event_id: id,
            event_type: event_type.to_owned(),
        },
        topic: "user.events.v1".to_owned(),
        envelope: json!({
            "id": id.to_string(),
            "type": event_type,
            "occurredAt": "2027-01-01T00:00:00Z",
            "data": data,
        }),
    }
}

/// One increment: the counter and its labels.
type Increment = (Counter, Vec<(Label, String)>);

/// What a test saw incremented.
#[derive(Debug, Default)]
pub(crate) struct SeenMetrics {
    seen: Mutex<Vec<Increment>>,
}

impl SeenMetrics {
    /// How many times `counter` was incremented.
    pub(crate) fn count(&self, counter: Counter) -> usize {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|(seen, _labels)| *seen == counter)
            .count()
    }

    /// The labels of every increment of `counter`.
    pub(crate) fn labels(&self, counter: Counter) -> Vec<Vec<(Label, String)>> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|(seen, _labels)| *seen == counter)
            .map(|(_counter, labels)| labels.clone())
            .collect()
    }
}

impl Metrics for SeenMetrics {
    fn increment(&self, counter: Counter, labels: &[(Label, &str)]) {
        self.seen.lock().unwrap().push((
            counter,
            labels
                .iter()
                .map(|(label, value)| (*label, (*value).to_owned()))
                .collect(),
        ));
    }

    fn set(&self, _gauge: Gauge, _value: f64) {}

    fn observe(&self, _histogram: Histogram, _labels: &[(Label, &str)], _value: f64) {}
}
