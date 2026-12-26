//! `service outbox-relay`: publishes the pending outbox rows to Kafka until stopped.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use shared_application::outbox::{OutboxRelay, RegistryRelayMetrics, RelayPorts, RelaySettings};
use shared_domain::port::messaging::Heartbeat;
use shared_domain::{BoxError, Clock};
use shared_infrastructure::clock::SystemClock;
use shared_infrastructure::heartbeat::FileHeartbeat;
use shared_infrastructure::kafka::{KrafkaMetadata, KrafkaPublisher};
use shared_infrastructure::persistence::connect_lazy_as;
use shared_infrastructure::persistence::outbox::{OutboxLease, PgOutboxStore};
use shared_infrastructure::telemetry::PrometheusMetrics;
use sqlx::PgPool;

use crate::cli::WorkerArgs;
use crate::command::serve;
use crate::command::worker::{self, Stop};
use crate::config::WorkerSettings;

/// How long the relay waits before it asks a broker that did not answer again.
const BROKER_RETRY: Duration = Duration::from_secs(5);

/// The heartbeat of the relay, withheld until the broker has answered once. A relay with wrong
/// broker settings never passes its startup probe, so the rollout that brought them stops at it.
/// After that first answer an outage of the broker does not stop the beat.
#[derive(Debug)]
struct ProvenHeartbeat {
    proven: Arc<AtomicBool>,
    beat: FileHeartbeat,
}

impl Heartbeat for ProvenHeartbeat {
    fn beat(&self) {
        if self.proven.load(Ordering::Relaxed) {
            self.beat.beat();
        }
    }
}

/// The heartbeat file of `settings`, beaten once `proven` is set.
fn heartbeat(settings: &WorkerSettings, proven: Arc<AtomicBool>) -> ProvenHeartbeat {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    ProvenHeartbeat {
        proven,
        beat: FileHeartbeat::new(PathBuf::from(&settings.kafka.worker_heartbeat_file), clock),
    }
}

/// Removes the heartbeat file that an earlier process left in the pod, so that the startup probe
/// cannot pass on a proof that this process has not made.
fn forget_heartbeat(file: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(file) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Asks the broker for its metadata, with the settings that the relay publishes with, until it
/// answers. It then lets `heartbeat` beat and beats it at once, so that the startup probe does not
/// wait for the next round of an idle relay.
async fn prove_broker(metadata: KrafkaMetadata, heartbeat: Arc<ProvenHeartbeat>) {
    while metadata.fetch().await.is_err() {
        tokio::time::sleep(BROKER_RETRY).await;
    }
    heartbeat.proven.store(true, Ordering::Relaxed);
    heartbeat.beat();
}

/// The relay over `pool` and the real adapters, counting in `metrics` and beating `heartbeat`.
/// Nothing is contacted before the first round.
fn relay(
    settings: &WorkerSettings,
    pool: PgPool,
    metrics: Arc<PrometheusMetrics>,
    heartbeat: Arc<dyn Heartbeat>,
) -> OutboxRelay {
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
            heartbeat,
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
    forget_heartbeat(Path::new(&settings.kafka.worker_heartbeat_file))?;
    let sampling = worker::sample_pool(&metrics, &pool);
    let heartbeat = Arc::new(heartbeat(settings, Arc::new(AtomicBool::new(false))));
    let proving = tokio::spawn(prove_broker(
        KrafkaMetadata::new(settings.client.clone()),
        Arc::clone(&heartbeat),
    ));
    relay(settings, pool, metrics, heartbeat).run(stop).await;
    proving.abort();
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
