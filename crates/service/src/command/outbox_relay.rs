//! `service outbox-relay`: publishes the pending outbox rows to Kafka until stopped.

use std::process::ExitCode;
use std::sync::Arc;

use shared_application::metrics::sampler::{SAMPLE_INTERVAL, Sampler};
use shared_application::outbox::relay::RegistryRelayMetrics;
use shared_application::outbox::{OutboxRelay, RelayPorts};
use shared_domain::Clock;
use shared_infrastructure::clock::SystemClock;
use shared_infrastructure::heartbeat::FileHeartbeat;
use shared_infrastructure::kafka::{KafkaSettings, KrafkaPublisher};
use shared_infrastructure::persistence::connect_lazy;
use shared_infrastructure::persistence::outbox::PgOutboxStore;
use shared_infrastructure::telemetry::prometheus::PrometheusMetrics;

use crate::cli::ServeArgs;
use crate::command::worker::{self, Stop, Work};
use crate::config::Config;

/// The relay over `store` and the brokers. Nothing is contacted before the first round.
fn relay(
    config: &Config,
    kafka: &KafkaSettings,
    store: PgOutboxStore,
    metrics: Arc<PrometheusMetrics>,
) -> OutboxRelay {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    OutboxRelay::new(
        RelayPorts {
            store: Arc::new(store),
            publisher: Arc::new(KrafkaPublisher::new(kafka.clone())),
            metrics: Arc::new(RegistryRelayMetrics::new(metrics)),
            heartbeat: Arc::new(FileHeartbeat::new(
                config.messaging.heartbeat_file.clone(),
                clock,
            )),
        },
        config.messaging.relay,
    )
}

/// Publishes until `stop` completes; beside it, samples the backlog and removes old published
/// rows.
async fn execute(
    config: &Config,
    kafka: &KafkaSettings,
    stop: Stop,
    metrics: Arc<PrometheusMetrics>,
) -> Result<(), shared_domain::BoxError> {
    let pool = connect_lazy(&config.database)?;
    let store = PgOutboxStore::new(pool).with_lease(config.messaging.outbox_lease);
    let registry = Arc::<PrometheusMetrics>::clone(&metrics);
    let sampler = Sampler::new(registry, SAMPLE_INTERVAL).with_outbox(Arc::new(store.clone()));
    let sampling = tokio::spawn(async move { sampler.run(std::future::pending::<()>()).await });
    let retention = config.messaging.published_retention;
    let old = store.clone();
    let purging = worker::spawn_purge(move |limit| {
        let store = old.clone();
        async move { store.purge_published(retention, limit).await }
    });
    relay(config, kafka, store, metrics).run(stop).await;
    sampling.abort();
    purging.abort();
    Ok(())
}

fn body<'a>(
    config: &'a Config,
    kafka: &'a KafkaSettings,
    stop: Stop,
    metrics: Arc<PrometheusMetrics>,
) -> Work<'a> {
    Box::pin(execute(config, kafka, stop, metrics))
}

/// Relays until SIGTERM or SIGINT.
pub(crate) fn run(args: ServeArgs) -> ExitCode {
    worker::run(args, "outbox-relay", body)
}
