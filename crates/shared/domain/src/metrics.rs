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
    /// Name of a Kafka topic, without the retry or dead-letter suffix.
    Topic,
    /// Name of a rate limiter of the catalogue.
    Limiter,
    /// Step of a call to Valkey: `ping`, `connect` or `command`.
    Stage,
    /// What a store is used for: `rate_limit`, `lockout`, `second_factor`, `social_state` or
    /// `resend`.
    Use,
    /// Whether the standby answered: `served` or `failed`.
    Outcome,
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
            Self::Topic => "topic",
            Self::Limiter => "limiter",
            Self::Stage => "stage",
            Self::Use => "use",
            Self::Outcome => "outcome",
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
    /// Accounts locked by too many failed sign-ins.
    AccountLockouts,
    /// Requests refused by a rate limiter.
    RateLimitRejections,
    /// Uses of Valkey that decide a request and that it did not answer, also those that the database
    /// made good, and requests refused because no store of the rate limiters could answer. The read
    /// cache and the call of the health check itself do not count here.
    RateLimitStoreFailures,
    /// Calls to Valkey that failed, also those that a new connection made good.
    ValkeyCallFailures,
    /// Times the breaker of Valkey opened.
    ValkeyBreakerOpened,
    /// Uses that were put to the database in place of Valkey.
    StoreFallback,
    /// Messages a consumer handled, by topic.
    ConsumerMessagesConsumed,
    /// Messages a consumer could not handle and sent to a retry or dead-letter topic, by topic.
    ConsumerMessagesFailed,
    /// Records that no dead-letter topic would take, by topic.
    ConsumerMessagesDropped,
}

impl Counter {
    /// Every counter, in the order of the exposition.
    pub const ALL: [Self; 17] = [
        Self::EndpointInvocations,
        Self::EndpointOperations,
        Self::UsersRegistered,
        Self::UsersUpdated,
        Self::PasswordResetRequests,
        Self::EventSubscriberFailures,
        Self::OutboxPublishFailures,
        Self::ClientAddressFallbacks,
        Self::AccountLockouts,
        Self::RateLimitRejections,
        Self::RateLimitStoreFailures,
        Self::ValkeyCallFailures,
        Self::ValkeyBreakerOpened,
        Self::StoreFallback,
        Self::ConsumerMessagesConsumed,
        Self::ConsumerMessagesFailed,
        Self::ConsumerMessagesDropped,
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
            Self::AccountLockouts => "user_service_account_lockouts_total",
            Self::RateLimitRejections => "user_service_rate_limit_rejections_total",
            Self::RateLimitStoreFailures => "user_service_rate_limit_store_failures_total",
            Self::ValkeyCallFailures => "user_service_valkey_call_failures_total",
            Self::ValkeyBreakerOpened => "user_service_valkey_breaker_opened_total",
            Self::StoreFallback => "user_service_store_fallback_total",
            Self::ConsumerMessagesConsumed => "user_service_consumer_messages_consumed_total",
            Self::ConsumerMessagesFailed => "user_service_consumer_messages_failed_total",
            Self::ConsumerMessagesDropped => "user_service_consumer_messages_dropped_total",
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
            Self::AccountLockouts => "Accounts locked by too many failed sign-ins.",
            Self::RateLimitRejections => "Requests refused by a rate limiter.",
            Self::RateLimitStoreFailures => {
                "Uses of Valkey that decide a request and got no answer, and requests refused because no store answered."
            }
            Self::ValkeyCallFailures => "Calls to Valkey that failed, by step and reason.",
            Self::ValkeyBreakerOpened => "Times the breaker of Valkey opened.",
            Self::StoreFallback => {
                "Uses that were put to the database in place of Valkey, by use and outcome."
            }
            Self::ConsumerMessagesConsumed => "Messages a consumer handled.",
            Self::ConsumerMessagesFailed => {
                "Messages a consumer could not handle and sent to a retry or dead-letter topic."
            }
            Self::ConsumerMessagesDropped => {
                "Messages a consumer committed past because the broker refused the dead letter."
            }
        }
    }

    /// The labels of the counter; nothing else may be attached to it.
    #[must_use]
    pub const fn labels(self) -> &'static [Label] {
        match self {
            Self::EndpointInvocations => &[Label::Endpoint, Label::Operation],
            Self::EndpointOperations => &[Label::Endpoint, Label::Operation, Label::Status],
            Self::EventSubscriberFailures => &[Label::Subscriber],
            Self::OutboxPublishFailures => &[Label::Reason],
            Self::RateLimitRejections => &[Label::Limiter],
            Self::ValkeyCallFailures => &[Label::Stage, Label::Reason],
            Self::StoreFallback => &[Label::Use, Label::Outcome],
            Self::ConsumerMessagesConsumed
            | Self::ConsumerMessagesFailed
            | Self::ConsumerMessagesDropped => &[Label::Topic],
            Self::UsersRegistered
            | Self::UsersUpdated
            | Self::PasswordResetRequests
            | Self::ClientAddressFallbacks
            | Self::AccountLockouts
            | Self::RateLimitStoreFailures
            | Self::ValkeyBreakerOpened => &[],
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
    /// Sign-up mails ordered since midnight UTC.
    SignupMailsToday,
    /// Sign-up mails that a day may order; 0 is no limit.
    SignupMailDailyLimit,
    /// Most connections the database pool opens.
    DbPoolMaxConnections,
    /// Connections the database pool holds open, idle or not.
    DbPoolOpenConnections,
    /// Open connections of the database pool that nobody uses.
    DbPoolIdleConnections,
    /// Open connections of the database pool that a query uses.
    DbPoolInUseConnections,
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
    /// Open connections of the API listener.
    HttpOpenConnections,
    /// 1 while the breaker of Valkey is open, a probe under way included, and 0 otherwise.
    ValkeyBreakerOpen,
}

impl Gauge {
    /// Every gauge, in the order of the exposition.
    pub const ALL: [Self; 17] = [
        Self::OutboxPending,
        Self::OutboxOldestAgeSeconds,
        Self::MailDeliveryBacklog,
        Self::MailDeliveriesFailedUnacknowledged,
        Self::SignupMailsToday,
        Self::SignupMailDailyLimit,
        Self::DbPoolMaxConnections,
        Self::DbPoolOpenConnections,
        Self::DbPoolIdleConnections,
        Self::DbPoolInUseConnections,
        Self::ConsumerLastPollTimestampSeconds,
        Self::ConsumerLastProcessedTimestampSeconds,
        Self::ConsumerLag,
        Self::DeadLetterMessages,
        Self::ConsumerBacklogLastSuccessTimestampSeconds,
        Self::HttpOpenConnections,
        Self::ValkeyBreakerOpen,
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
            Self::SignupMailsToday => "user_service_signup_mails_today",
            Self::SignupMailDailyLimit => "user_service_signup_mail_daily_limit",
            Self::DbPoolMaxConnections => "user_service_db_pool_max_connections",
            Self::DbPoolOpenConnections => "user_service_db_pool_open_connections",
            Self::DbPoolIdleConnections => "user_service_db_pool_idle_connections",
            Self::DbPoolInUseConnections => "user_service_db_pool_in_use_connections",
            Self::ConsumerLastPollTimestampSeconds => {
                "user_service_consumer_last_poll_timestamp_seconds"
            }
            Self::ConsumerLastProcessedTimestampSeconds => {
                "user_service_consumer_last_processed_timestamp_seconds"
            }
            Self::ConsumerLag => "user_service_consumer_lag",
            Self::DeadLetterMessages => "user_service_dead_letter_messages",
            Self::ConsumerBacklogLastSuccessTimestampSeconds => {
                "user_service_consumer_backlog_last_success_timestamp_seconds"
            }
            Self::HttpOpenConnections => "user_service_http_open_connections",
            Self::ValkeyBreakerOpen => "user_service_valkey_breaker_open",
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
            Self::SignupMailsToday => "Sign-up mails ordered since midnight UTC.",
            Self::SignupMailDailyLimit => "Sign-up mails that a day may order; 0 is no limit.",
            Self::DbPoolMaxConnections => "Most connections the database pool opens.",
            Self::DbPoolOpenConnections => "Connections the database pool holds open.",
            Self::DbPoolIdleConnections => "Open database connections that nobody uses.",
            Self::DbPoolInUseConnections => "Open database connections that a query uses.",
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
            Self::HttpOpenConnections => "Open connections of the API listener.",
            Self::ValkeyBreakerOpen => {
                "1 while a breaker of Valkey is open, also while a call probes it, 0 otherwise."
            }
        }
    }
}

/// A histogram of the catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Histogram {
    /// Seconds from the arrival of an API request to its response.
    HttpRequestDuration,
    /// Seconds a call to Valkey took that was answered in time.
    ValkeyCallDuration,
    /// Seconds the database took to answer in place of Valkey.
    StoreFallbackTime,
}

impl Histogram {
    /// Every histogram, in the order of the exposition.
    pub const ALL: [Self; 3] = [
        Self::HttpRequestDuration,
        Self::ValkeyCallDuration,
        Self::StoreFallbackTime,
    ];

    /// Upper bounds of the buckets in seconds, ascending; the `+Inf` bucket is implied.
    pub const BUCKETS: [f64; 11] = [
        0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
    ];

    /// The metric name in the exposition format (the base of `_bucket`, `_sum` and `_count`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::HttpRequestDuration => "user_service_http_request_duration_seconds",
            Self::ValkeyCallDuration => "user_service_valkey_call_duration_seconds",
            Self::StoreFallbackTime => "user_service_store_fallback_duration_seconds",
        }
    }

    /// The help text.
    #[must_use]
    pub const fn help(self) -> &'static str {
        match self {
            Self::HttpRequestDuration => {
                "Seconds from the arrival of an API request to its response."
            }
            Self::ValkeyCallDuration => "Seconds a call to Valkey took that was answered in time.",
            Self::StoreFallbackTime => {
                "Seconds the database took to answer, or to fail, in place of Valkey."
            }
        }
    }

    /// The labels of the histogram; nothing else may be attached to it.
    #[must_use]
    pub const fn labels(self) -> &'static [Label] {
        match self {
            Self::HttpRequestDuration => &[Label::Endpoint, Label::Operation, Label::Status],
            Self::ValkeyCallDuration => &[Label::Stage],
            Self::StoreFallbackTime => &[],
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

    /// Adds `value` to the series of `histogram` with `labels`, with the same rules for labels as
    /// [`Metrics::increment`].
    fn observe(&self, histogram: Histogram, labels: &[(Label, &str)], value: f64);
}

/// Records nothing; the default of a component that is not wired to a registry.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoMetrics;

impl Metrics for NoMetrics {
    fn increment(&self, _counter: Counter, _labels: &[(Label, &str)]) {}

    fn set(&self, _gauge: Gauge, _value: f64) {}

    fn observe(&self, _histogram: Histogram, _labels: &[(Label, &str)], _value: f64) {}
}

#[cfg(test)]
mod tests;
