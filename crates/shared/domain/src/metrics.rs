//! The metric catalogue (FR-18) and the port that records it.
//!
//! Names, help texts and label names are fixed here, so no caller can invent a metric or a label
//! and every exposed series stays bounded.

/// A label of a counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Label {
    /// Route template of the endpoint, never the concrete path.
    Endpoint,
    /// HTTP method of the request, in lower case.
    Operation,
    /// Class of the response status: `2xx`, `3xx`, `4xx` or `5xx`.
    Status,
    /// Name of an event subscriber.
    Subscriber,
    /// Short, fixed reason of a failure.
    Reason,
}

impl Label {
    /// The label name in the exposition format.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Endpoint => "endpoint",
            Self::Operation => "operation",
            Self::Status => "status",
            Self::Subscriber => "subscriber",
            Self::Reason => "reason",
        }
    }
}

/// A counter of the catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Counter {
    /// Requests to an endpoint.
    EndpointInvocations,
    /// Completed requests to an endpoint by status class.
    EndpointOperations,
    /// Users registered.
    UsersRegistered,
    /// Users updated.
    UsersUpdated,
    /// Password-reset requests accepted.
    PasswordResetRequests,
    /// Event subscribers that failed.
    EventSubscriberFailures,
    /// Outbox messages that could not be published.
    OutboxPublishFailures,
    /// Requests whose client address fell back to the peer address (FR-35).
    ClientAddressFallbacks,
}

impl Counter {
    /// Every counter, in the order of the exposition.
    pub const ALL: [Self; 8] = [
        Self::EndpointInvocations,
        Self::EndpointOperations,
        Self::UsersRegistered,
        Self::UsersUpdated,
        Self::PasswordResetRequests,
        Self::EventSubscriberFailures,
        Self::OutboxPublishFailures,
        Self::ClientAddressFallbacks,
    ];

    /// The metric name in the exposition format.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::EndpointInvocations => "user_service_endpoint_invocations_total",
            Self::EndpointOperations => "user_service_endpoint_operations_total",
            Self::UsersRegistered => "user_service_users_registered_total",
            Self::UsersUpdated => "user_service_users_updated_total",
            Self::PasswordResetRequests => "user_service_password_reset_requests_total",
            Self::EventSubscriberFailures => "user_service_event_subscriber_failures_total",
            Self::OutboxPublishFailures => "user_service_outbox_publish_failures_total",
            Self::ClientAddressFallbacks => "user_service_client_address_fallbacks_total",
        }
    }

    /// The help text.
    #[must_use]
    pub const fn help(self) -> &'static str {
        match self {
            Self::EndpointInvocations => "Requests to an endpoint.",
            Self::EndpointOperations => "Completed requests to an endpoint by status class.",
            Self::UsersRegistered => "Users registered.",
            Self::UsersUpdated => "Users updated.",
            Self::PasswordResetRequests => "Password reset requests accepted.",
            Self::EventSubscriberFailures => "Event subscribers that failed.",
            Self::OutboxPublishFailures => "Outbox messages that could not be published.",
            Self::ClientAddressFallbacks => {
                "Requests whose client address fell back to the peer address."
            }
        }
    }

    /// The labels of the counter; nothing else may be attached to it.
    #[must_use]
    pub const fn labels(self) -> &'static [Label] {
        match self {
            Self::EndpointInvocations => &[Label::Endpoint, Label::Operation],
            Self::EndpointOperations => &[Label::Endpoint, Label::Status],
            Self::EventSubscriberFailures => &[Label::Subscriber],
            Self::OutboxPublishFailures => &[Label::Reason],
            Self::UsersRegistered
            | Self::UsersUpdated
            | Self::PasswordResetRequests
            | Self::ClientAddressFallbacks => &[],
        }
    }
}

/// A gauge of the catalogue; none has labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Gauge {
    /// Outbox messages not yet published.
    OutboxPending,
    /// Age in seconds of the oldest unpublished outbox message.
    OutboxOldestAgeSeconds,
    /// Mail deliveries waiting to be sent.
    MailDeliveryBacklog,
    /// Failed mail deliveries nobody has acknowledged.
    MailDeliveriesFailedUnacknowledged,
}

impl Gauge {
    /// Every gauge, in the order of the exposition.
    pub const ALL: [Self; 4] = [
        Self::OutboxPending,
        Self::OutboxOldestAgeSeconds,
        Self::MailDeliveryBacklog,
        Self::MailDeliveriesFailedUnacknowledged,
    ];

    /// The metric name in the exposition format.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::OutboxPending => "user_service_outbox_pending",
            Self::OutboxOldestAgeSeconds => "user_service_outbox_oldest_age_seconds",
            Self::MailDeliveryBacklog => "user_service_mail_delivery_backlog",
            Self::MailDeliveriesFailedUnacknowledged => {
                "user_service_mail_deliveries_failed_unacknowledged"
            }
        }
    }

    /// The help text.
    #[must_use]
    pub const fn help(self) -> &'static str {
        match self {
            Self::OutboxPending => "Outbox messages not yet published.",
            Self::OutboxOldestAgeSeconds => {
                "Age in seconds of the oldest unpublished outbox message."
            }
            Self::MailDeliveryBacklog => "Mail deliveries waiting to be sent.",
            Self::MailDeliveriesFailedUnacknowledged => {
                "Failed mail deliveries nobody has acknowledged."
            }
        }
    }
}

/// Records the metrics of the catalogue.
///
/// Recording never fails and never blocks a request.
pub trait Metrics: std::fmt::Debug + Send + Sync {
    /// Adds one to the series of `counter` with `labels`; a label the counter does not have is
    /// ignored, a label it has but is not given reads as empty.
    fn increment(&self, counter: Counter, labels: &[(Label, &str)]);

    /// Sets `gauge` to `value`.
    fn set(&self, gauge: Gauge, value: f64);
}

/// Records nothing; the default of a component that is not wired to a registry.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoMetrics;

impl Metrics for NoMetrics {
    fn increment(&self, _counter: Counter, _labels: &[(Label, &str)]) {}

    fn set(&self, _gauge: Gauge, _value: f64) {}
}

#[cfg(test)]
mod tests;
