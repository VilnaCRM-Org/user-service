//! `service consume`: applies the domain events of the events topic once each until stopped.

use std::path::PathBuf;
use std::pin::Pin;
use std::process::ExitCode;
use std::sync::Arc;

use shared_application::consumer::dead_letter::retry_topic;
use shared_application::consumer::{
    ConsumerPorts, ConsumerSettings, HandlerRegistry, MessageConsumer, RetryPolicy,
};
use shared_domain::{BoxError, Clock};
use shared_infrastructure::clock::SystemClock;
use shared_infrastructure::heartbeat::FileHeartbeat;
use shared_infrastructure::kafka::{KrafkaPublisher, KrafkaSource, SourceConfig};
use shared_infrastructure::persistence::connect_lazy;
use shared_infrastructure::persistence::processed_messages::{
    PgProcessedMessages, ProcessedWindow,
};
use shared_infrastructure::telemetry::PrometheusMetrics;
use sqlx::PgPool;

use crate::cli::WorkerArgs;
use crate::command::serve;
use crate::command::worker::{self, Stop};
use crate::config::WorkerSettings;

/// The most records one poll hands out.
const POLL_RECORDS: u16 = 100;

/// The handlers of the consumer, one registration per event type. The stories that own a
/// subscriber add its line here.
fn handlers() -> HandlerRegistry {
    HandlerRegistry::new()
}

/// The consumer over `pool` and the real adapters, counting in `metrics`. Nothing is contacted
/// before the first poll.
fn consumer(
    settings: &WorkerSettings,
    pool: PgPool,
    metrics: Arc<PrometheusMetrics>,
) -> MessageConsumer {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let kafka = &settings.kafka;
    let topics = vec![kafka.events_topic.clone(), retry_topic(&kafka.events_topic)];
    MessageConsumer::new(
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
            handlers: Arc::new(handlers()),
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
    )
}

async fn execute(
    settings: &WorkerSettings,
    stop: Stop,
    metrics: Arc<PrometheusMetrics>,
) -> Result<(), BoxError> {
    let pool = connect_lazy(&settings.database)?;
    let sampling = worker::sample_pool(&metrics, &pool);
    let ended = consumer(settings, pool, metrics).run(stop).await;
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
