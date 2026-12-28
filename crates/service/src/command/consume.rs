//! `service consume`: applies the events of the events topic once each until stopped.

use std::process::ExitCode;
use std::sync::Arc;

use shared_application::consumer::dead_letter::{dead_letter_topic, retry_topic};
use shared_application::consumer::{
    ConsumerPorts, ConsumerSettings, DuplicateHandler, HandlerRegistry, MessageConsumer,
};
use shared_application::metrics::sampler::{SAMPLE_INTERVAL, Sampler};
use shared_domain::{BoxError, Clock};
use shared_infrastructure::clock::SystemClock;
use shared_infrastructure::heartbeat::FileHeartbeat;
use shared_infrastructure::kafka::{
    BacklogTarget, KafkaSettings, KrafkaBacklog, KrafkaPublisher, KrafkaSource, SourceConfig,
};
use shared_infrastructure::persistence::connect_lazy;
use shared_infrastructure::persistence::processed_messages::PgProcessedMessages;
use shared_infrastructure::telemetry::prometheus::PrometheusMetrics;
use some_module_application::LogExampleApiResourceCreated;
use some_module_domain::ExampleApiResourceCreated;

use crate::cli::ServeArgs;
use crate::command::redrive;
use crate::command::worker::{self, Stop, Work};
use crate::config::{Config, Messaging};

/// The most records one poll hands out.
const POLL_RECORDS: u16 = 100;

/// The handlers of the events this service consumes.
///
/// # Errors
///
/// [`DuplicateHandler`] when an event type has two handlers.
pub(crate) fn handlers() -> Result<HandlerRegistry, DuplicateHandler> {
    HandlerRegistry::new().register(
        ExampleApiResourceCreated::NAME,
        Arc::new(LogExampleApiResourceCreated),
    )
}

/// The events topic and its retry topic.
fn consumed_topics(messaging: &Messaging) -> Vec<String> {
    vec![
        messaging.events_topic.clone(),
        retry_topic(&messaging.events_topic),
    ]
}

/// The probe of the consumer lag (the events and retry topics of the group) and of the dead
/// letters (the dead-letter topic, behind the group of `redrive`).
fn backlog_probe(messaging: &Messaging, kafka: &KafkaSettings) -> KrafkaBacklog {
    let consumed = BacklogTarget {
        group: messaging.consumer_group.clone(),
        topics: consumed_topics(messaging),
    };
    let dead = BacklogTarget {
        group: redrive::group(&messaging.consumer_group),
        topics: vec![dead_letter_topic(&messaging.events_topic)],
    };
    KrafkaBacklog::new(kafka.clone(), consumed, dead)
}

/// Consumes until `stop` completes; beside it, samples the backlogs and removes expired entries of
/// the processed-message log.
async fn execute(
    config: &Config,
    kafka: &KafkaSettings,
    stop: Stop,
    metrics: Arc<PrometheusMetrics>,
) -> Result<(), BoxError> {
    let messaging = &config.messaging;
    let processed = PgProcessedMessages::new(connect_lazy(&config.database)?, messaging.processed);
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let registry = Arc::<PrometheusMetrics>::clone(&metrics);
    let sampler = Sampler::new(registry, SAMPLE_INTERVAL).with_consumer_backlog(
        Arc::new(backlog_probe(messaging, kafka)),
        Arc::clone(&clock),
    );
    let sampling = tokio::spawn(async move { sampler.run(std::future::pending::<()>()).await });
    let old = processed.clone();
    let purging = worker::spawn_purge(move |limit| {
        let processed = old.clone();
        async move { processed.purge_expired(limit).await }
    });
    let consumer = MessageConsumer::new(
        ConsumerPorts {
            source: Arc::new(KrafkaSource::new(
                kafka.clone(),
                SourceConfig {
                    group: messaging.consumer_group.clone(),
                    topics: consumed_topics(messaging),
                    max_records: POLL_RECORDS,
                },
            )),
            publisher: Arc::new(KrafkaPublisher::new(kafka.clone())),
            processed: Arc::new(processed),
            heartbeat: Arc::new(FileHeartbeat::new(
                messaging.heartbeat_file.clone(),
                Arc::clone(&clock),
            )),
            handlers: Arc::new(handlers()?),
            metrics,
            clock,
        },
        ConsumerSettings {
            policy: messaging.retry,
            poll_wait: messaging.poll_wait,
        },
    );
    let ended = consumer.run(stop).await;
    sampling.abort();
    purging.abort();
    Ok(ended?)
}

fn body<'a>(
    config: &'a Config,
    kafka: &'a KafkaSettings,
    stop: Stop,
    metrics: Arc<PrometheusMetrics>,
) -> Work<'a> {
    Box::pin(execute(config, kafka, stop, metrics))
}

/// Consumes until SIGTERM or SIGINT.
pub(crate) fn run(args: ServeArgs) -> ExitCode {
    worker::run(args, "consume", body)
}

#[cfg(test)]
mod tests;
