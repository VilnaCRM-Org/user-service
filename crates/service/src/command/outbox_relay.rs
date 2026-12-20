//! `service outbox-relay`: publishes the pending outbox rows to Kafka until stopped.

use std::path::PathBuf;
use std::pin::Pin;
use std::process::ExitCode;
use std::sync::Arc;

use shared_application::outbox::{OutboxRelay, RegistryRelayMetrics, RelayPorts, RelaySettings};
use shared_domain::{BoxError, Clock};
use shared_infrastructure::clock::SystemClock;
use shared_infrastructure::heartbeat::FileHeartbeat;
use shared_infrastructure::kafka::KrafkaPublisher;
use shared_infrastructure::persistence::connect_lazy_as;
use shared_infrastructure::persistence::outbox::{OutboxLease, PgOutboxStore};
use shared_infrastructure::telemetry::PrometheusMetrics;
use sqlx::PgPool;

use crate::cli::WorkerArgs;
use crate::command::serve;
use crate::command::worker::{self, Stop};
use crate::config::WorkerSettings;

/// The relay over `pool` and the real adapters, counting in `metrics`. Nothing is contacted before
/// the first round.
fn relay(settings: &WorkerSettings, pool: PgPool, metrics: Arc<PrometheusMetrics>) -> OutboxRelay {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    OutboxRelay::new(
        RelayPorts {
            store: Arc::new(
                PgOutboxStore::new(pool, Arc::clone(&clock)).with_lease(OutboxLease {
                    duration: settings.kafka.outbox_lease,
                    publish_timeout: settings.kafka.delivery_timeout,
                }),
            ),
            publisher: Arc::new(KrafkaPublisher::new(settings.client.clone())),
            metrics: Arc::new(RegistryRelayMetrics::new(metrics)),
            heartbeat: Arc::new(FileHeartbeat::new(
                PathBuf::from(&settings.kafka.worker_heartbeat_file),
                clock,
            )),
        },
        RelaySettings {
            batch: settings.kafka.outbox_batch_size,
            idle: settings.kafka.outbox_poll_interval,
        },
    )
}

async fn execute(
    settings: &WorkerSettings,
    stop: Stop,
    metrics: Arc<PrometheusMetrics>,
) -> Result<(), BoxError> {
    let pool = connect_lazy_as(&settings.database, "outbox-relay")?;
    let sampling = worker::sample_pool(&metrics, &pool);
    relay(settings, pool, metrics).run(stop).await;
    sampling.abort();
    Ok(())
}

fn body(
    settings: &WorkerSettings,
    stop: Stop,
    metrics: Arc<PrometheusMetrics>,
) -> Pin<Box<dyn Future<Output = Result<(), BoxError>> + Send + '_>> {
    Box::pin(execute(settings, stop, metrics))
}

/// Relays until SIGTERM or SIGINT: 0 on a clean stop, 1 on a failure, 2 for an invalid
/// configuration.
pub fn run(args: &WorkerArgs) -> ExitCode {
    match WorkerSettings::from_args(args) {
        Ok(settings) => worker::run(&settings, "outbox-relay", body),
        Err(errors) => serve::reject(&errors),
    }
}

#[cfg(test)]
mod tests;
