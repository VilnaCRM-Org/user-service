//! The metric catalogue and the port that records it.
//!
//! Names, help texts and label names are fixed here, so no caller can invent a metric or a label
//! and every exposed series stays bounded.

/// A label of a series.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Label {
    /// HTTP method of the request.
    Method,
    /// Route template of the request, never the concrete path.
    Route,
    /// Status code of the response.
    StatusCode,
    /// Short, fixed reason of a failure.
    Reason,
    /// Name of a topic, without the retry or dead-letter suffix.
    Topic,
}

impl Label {
    /// The label name in the exposition format.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Method => "http_request_method",
            Self::Route => "http_route",
            Self::StatusCode => "http_response_status_code",
            Self::Reason => "reason",
            Self::Topic => "topic",
        }
    }
}

/// A counter of the catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Counter {
    /// Outbox messages that could not be published.
    OutboxPublishFailures,
    /// Messages a consumer handled, by topic.
    ConsumerMessagesConsumed,
    /// Messages a consumer could not handle and sent to a retry or dead-letter topic, by topic.
    ConsumerMessagesFailed,
    /// Messages a consumer committed past because the broker refused their dead letter, by topic.
    ConsumerMessagesDropped,
}

impl Counter {
    /// Every counter, in the order of the exposition.
    pub const ALL: [Self; 4] = [
        Self::OutboxPublishFailures,
        Self::ConsumerMessagesConsumed,
        Self::ConsumerMessagesFailed,
        Self::ConsumerMessagesDropped,
    ];

    /// The metric name in the exposition format.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::OutboxPublishFailures => "outbox_publish_failures_total",
            Self::ConsumerMessagesConsumed => "consumer_messages_consumed_total",
            Self::ConsumerMessagesFailed => "consumer_messages_failed_total",
            Self::ConsumerMessagesDropped => "consumer_messages_dropped_total",
        }
    }

    /// The help text.
    #[must_use]
    pub const fn help(self) -> &'static str {
        match self {
            Self::OutboxPublishFailures => "Outbox messages that could not be published.",
            Self::ConsumerMessagesConsumed => "Messages a consumer handled.",
            Self::ConsumerMessagesFailed => {
                "Messages a consumer could not handle and sent to a retry or dead-letter topic."
            }
            Self::ConsumerMessagesDropped => {
                "Messages a consumer committed past because their dead letter was refused."
            }
        }
    }

    /// The labels of the counter; nothing else may be attached to it.
    #[must_use]
    pub const fn labels(self) -> &'static [Label] {
        match self {
            Self::OutboxPublishFailures => &[Label::Reason],
            Self::ConsumerMessagesConsumed
            | Self::ConsumerMessagesFailed
            | Self::ConsumerMessagesDropped => &[Label::Topic],
        }
    }
}

/// A gauge of the catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Gauge {
    /// HTTP requests that have arrived and have no response yet.
    HttpActiveRequests,
    /// Outbox messages not yet published.
    OutboxPending,
    /// Age in seconds of the oldest unpublished outbox message.
    OutboxOldestAgeSeconds,
    /// Unix time in seconds of the last successful poll of the consumer.
    ConsumerLastPollTimestampSeconds,
    /// Unix time in seconds of the last message the consumer handled.
    ConsumerLastProcessedTimestampSeconds,
    /// Records of the events topics that the consumer group has not committed yet.
    ConsumerLag,
    /// Records of the dead-letter topic that no redrive has republished yet.
    DeadLetterMessages,
    /// Unix time in seconds of the last sample that read both consumer backlogs.
    ConsumerBacklogLastSuccessTimestampSeconds,
}

impl Gauge {
    /// Every gauge, in the order of the exposition.
    pub const ALL: [Self; 8] = [
        Self::HttpActiveRequests,
        Self::OutboxPending,
        Self::OutboxOldestAgeSeconds,
        Self::ConsumerLastPollTimestampSeconds,
        Self::ConsumerLastProcessedTimestampSeconds,
        Self::ConsumerLag,
        Self::DeadLetterMessages,
        Self::ConsumerBacklogLastSuccessTimestampSeconds,
    ];

    /// The metric name in the exposition format.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::HttpActiveRequests => "http_server_active_requests",
            Self::OutboxPending => "outbox_pending",
            Self::OutboxOldestAgeSeconds => "outbox_oldest_age_seconds",
            Self::ConsumerLastPollTimestampSeconds => "consumer_last_poll_timestamp_seconds",
            Self::ConsumerLastProcessedTimestampSeconds => {
                "consumer_last_processed_timestamp_seconds"
            }
            Self::ConsumerLag => "consumer_lag",
            Self::DeadLetterMessages => "consumer_dead_letter_messages",
            Self::ConsumerBacklogLastSuccessTimestampSeconds => {
                "consumer_backlog_last_success_timestamp_seconds"
            }
        }
    }

    /// The help text.
    #[must_use]
    pub const fn help(self) -> &'static str {
        match self {
            Self::HttpActiveRequests => "HTTP requests in progress.",
            Self::OutboxPending => "Outbox messages not yet published.",
            Self::OutboxOldestAgeSeconds => {
                "Age in seconds of the oldest unpublished outbox message."
            }
            Self::ConsumerLastPollTimestampSeconds => {
                "Unix time in seconds of the last successful poll of the consumer."
            }
            Self::ConsumerLastProcessedTimestampSeconds => {
                "Unix time in seconds of the last message the consumer handled."
            }
            Self::ConsumerLag => {
                "Records of the events topics that the consumer group has not committed yet."
            }
            Self::DeadLetterMessages => {
                "Records of the dead-letter topic that no redrive has republished yet."
            }
            Self::ConsumerBacklogLastSuccessTimestampSeconds => {
                "Unix time in seconds of the last sample that read both consumer backlogs."
            }
        }
    }

    /// The labels of the gauge; nothing else may be attached to it.
    #[must_use]
    pub const fn labels(self) -> &'static [Label] {
        match self {
            Self::HttpActiveRequests => &[Label::Method],
            Self::OutboxPending
            | Self::OutboxOldestAgeSeconds
            | Self::ConsumerLastPollTimestampSeconds
            | Self::ConsumerLastProcessedTimestampSeconds
            | Self::ConsumerLag
            | Self::DeadLetterMessages
            | Self::ConsumerBacklogLastSuccessTimestampSeconds => &[],
        }
    }
}

/// A histogram of the catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Histogram {
    /// Seconds from the arrival of an HTTP request to its response.
    HttpRequestDuration,
}

impl Histogram {
    /// Every histogram, in the order of the exposition.
    pub const ALL: [Self; 1] = [Self::HttpRequestDuration];

    /// Upper bounds of the buckets in seconds, ascending; the `+Inf` bucket is implied.
    pub const BUCKETS: [f64; 11] = [
        0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
    ];

    /// The metric name in the exposition format (the base of `_bucket`, `_sum` and `_count`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::HttpRequestDuration => "http_server_request_duration_seconds",
        }
    }

    /// The help text.
    #[must_use]
    pub const fn help(self) -> &'static str {
        match self {
            Self::HttpRequestDuration => {
                "Seconds from the arrival of an HTTP request to its response."
            }
        }
    }

    /// The labels of the histogram; nothing else may be attached to it.
    #[must_use]
    pub const fn labels(self) -> &'static [Label] {
        match self {
            Self::HttpRequestDuration => &[Label::Method, Label::Route, Label::StatusCode],
        }
    }
}

/// Records the metrics of the catalogue.
///
/// Recording never fails and never blocks a request. For the labels of every method: a label the
/// metric does not have is ignored, a label it has but is not given reads as empty.
pub trait Metrics: std::fmt::Debug + Send + Sync {
    /// Adds one to the series of `counter` with `labels`.
    fn increment(&self, counter: Counter, labels: &[(Label, &str)]);

    /// Sets `gauge`, one without labels, to `value`.
    fn set(&self, gauge: Gauge, value: f64);

    /// Adds `delta`, which may be negative, to the series of `gauge` with `labels`.
    fn add(&self, gauge: Gauge, labels: &[(Label, &str)], delta: f64);

    /// Adds `value` to the series of `histogram` with `labels`.
    fn observe(&self, histogram: Histogram, labels: &[(Label, &str)], value: f64);
}

/// Records nothing; the default of a component that is not wired to a registry.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoMetrics;

impl Metrics for NoMetrics {
    fn increment(&self, _counter: Counter, _labels: &[(Label, &str)]) {}

    fn set(&self, _gauge: Gauge, _value: f64) {}

    fn add(&self, _gauge: Gauge, _labels: &[(Label, &str)], _delta: f64) {}

    fn observe(&self, _histogram: Histogram, _labels: &[(Label, &str)], _value: f64) {}
}

#[cfg(test)]
mod tests;
