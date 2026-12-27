//! `service consume`: applies the domain events of the events topic once each until stopped.

use std::path::PathBuf;
use std::pin::Pin;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use shared_application::consumer::dead_letter::{dead_letter_topic, retry_topic};
use shared_application::consumer::{
    ConsumerPorts, ConsumerSettings, HandlerRegistry, MessageConsumer, RetryPolicy,
};
use shared_domain::port::storage::StorageError;
use shared_domain::{BoxError, Clock, Counter, Label};
use shared_infrastructure::clock::SystemClock;
use shared_infrastructure::heartbeat::FileHeartbeat;
use shared_infrastructure::kafka::{
    BacklogTarget, KrafkaBacklog, KrafkaPublisher, KrafkaSource, SourceConfig,
};
use shared_infrastructure::persistence::connect_lazy_as;
use shared_infrastructure::persistence::processed_messages::{
    PgProcessedMessages, ProcessedWindow,
};
use shared_infrastructure::storage::ObjectStorage;
use shared_infrastructure::telemetry::PrometheusMetrics;
use sqlx::PgPool;
use user_application::subscriber::account_notifications::AccountNotificationSettings;
use user_infrastructure::persistence::{PgMailRecords, PgNotificationQueue};

use crate::bootstrap::avatars::storage_settings;
use crate::cli::WorkerArgs;
use crate::command::worker::{self, Stop};
use crate::command::{redrive, serve};
use crate::config::WorkerSettings;
use crate::consumers::{SubscriberPorts, registry};

/// The most records one poll hands out.
const POLL_RECORDS: u16 = 100;

/// How long a request to the bucket of the avatars may take.
const OBJECT_STORE_TIMEOUT: Duration = Duration::from_secs(10);

/// The handlers of the consumer: the subscribers of `crate::consumers` over the real adapters.
fn handlers(
    settings: &WorkerSettings,
    pool: &PgPool,
    metrics: Arc<PrometheusMetrics>,
) -> Result<HandlerRegistry, StorageError> {
    let store = ObjectStorage::new(&storage_settings(&settings.avatars, OBJECT_STORE_TIMEOUT))?;
    Ok(registry(&SubscriberPorts {
        store: Arc::new(store),
        mail_records: Arc::new(PgMailRecords::new(pool.clone())),
        metrics,
        notifications: Arc::new(PgNotificationQueue::new(pool.clone())),
        account_notifications: AccountNotificationSettings {
            enabled: settings.kafka.account_notifications_enabled,
            topic: settings.kafka.notification_topic.clone(),
        },
    }))
}

/// The consumer over `pool` and the real adapters, counting in `metrics`. Nothing is contacted
/// before the first poll.
///
/// # Errors
///
/// [`StorageError`] when the settings of the avatar store are unusable.
fn consumer(
    settings: &WorkerSettings,
    pool: PgPool,
    metrics: Arc<PrometheusMetrics>,
) -> Result<MessageConsumer, StorageError> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let handlers = handlers(settings, &pool, Arc::clone(&metrics))?;
    let kafka = &settings.kafka;
    let topics = vec![kafka.events_topic.clone(), retry_topic(&kafka.events_topic)];
    // Its alert looks for an increase, so the series must exist before the first drop.
    metrics.declare(
        Counter::ConsumerMessagesDropped,
        &[(Label::Topic, &kafka.events_topic)],
    );
    Ok(MessageConsumer::new(
        ConsumerPorts {
            source: Arc::new(KrafkaSource::new(
                settings.client.clone(),
                SourceConfig {
                    group: kafka.consumer_group.clone(),
                    topics,
                    max_records: POLL_RECORDS,
                },
            )),
            publisher: Arc::new(KrafkaPublisher::new(settings.client.clone())),
            processed: Arc::new(PgProcessedMessages::new(
                pool,
                Arc::clone(&clock),
                ProcessedWindow {
                    lease: kafka.processed_message_lease,
                    retention: kafka.processed_message_ttl,
                },
            )),
            heartbeat: Arc::new(FileHeartbeat::new(
                PathBuf::from(&kafka.worker_heartbeat_file),
                Arc::clone(&clock),
            )),
            handlers: Arc::new(handlers),
            metrics,
            clock,
        },
        ConsumerSettings {
            policy: RetryPolicy {
                max_attempts: kafka.consumer_max_attempts,
                delay: kafka.retry_delay,
            },
            poll_wait: kafka.consumer_poll_wait,
        },
    ))
}

/// The probe of the consumer lag (the events and retry topics of the group) and of the dead
/// letters (the dead-letter topic, behind the group of `service redrive`).
fn backlog_probe(settings: &WorkerSettings) -> KrafkaBacklog {
    let kafka = &settings.kafka;
    let consumed = BacklogTarget {
        group: kafka.consumer_group.clone(),
        topics: vec![kafka.events_topic.clone(), retry_topic(&kafka.events_topic)],
    };
    let dead = BacklogTarget {
        group: redrive::group(&kafka.consumer_group),
        topics: vec![dead_letter_topic(&kafka.events_topic)],
    };
    KrafkaBacklog::new(settings.client.clone(), consumed, dead)
}

async fn execute(
    settings: &WorkerSettings,
    stop: Stop,
    metrics: Arc<PrometheusMetrics>,
) -> Result<(), BoxError> {
    let pool = connect_lazy_as(&settings.database, "consume")?;
    let sampling = worker::sample_consumer(&metrics, &pool, Arc::new(backlog_probe(settings)));
    let ended = consumer(settings, pool, metrics)?.run(stop).await;
    sampling.abort();
    Ok(ended?)
}

fn body(
    settings: &WorkerSettings,
    stop: Stop,
    metrics: Arc<PrometheusMetrics>,
) -> Pin<Box<dyn Future<Output = Result<(), BoxError>> + Send + '_>> {
    Box::pin(execute(settings, stop, metrics))
}

/// Consumes until SIGTERM or SIGINT: 0 on a clean stop, 1 on a failure, 2 for an invalid
/// configuration.
pub fn run(args: &WorkerArgs) -> ExitCode {
    match WorkerSettings::from_args(args) {
        Ok(settings) => worker::run(&settings, "consume", body),
        Err(errors) => serve::reject(&errors),
    }
}

#[cfg(test)]
mod tests;
