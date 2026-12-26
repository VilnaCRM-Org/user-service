//! The frame of the long-running worker commands: logging, a runtime, SIGTERM and SIGINT.
//!
//! A worker gets a `Stop` future that completes on the first signal and ends its loop at the next
//! safe point; the frame returns 0 when the loop ended and 1 when it failed (an entry `<name> failed`
//! says why).

use std::future::Future;
use std::pin::Pin;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use shared_application::metrics::sampler::{SAMPLE_INTERVAL, Sampler};
use shared_domain::BoxError;
use shared_domain::port::sampling::ConsumerBacklogProbe;
use shared_infrastructure::clock::SystemClock;
use shared_infrastructure::persistence::pool::PgPoolProbe;
use shared_infrastructure::telemetry::PrometheusMetrics;
use sqlx::PgPool;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::command::serve::{self, Signals, log_signal};
use crate::config::{Management, WorkerSettings};
use crate::telemetry;

/// Time the management listener gets to finish its last scrape once the worker has stopped.
const MANAGEMENT_GRACE: Duration = Duration::from_secs(1);

/// Completes when the worker must stop.
pub type Stop = Pin<Box<dyn Future<Output = ()> + Send>>;

/// The body of a worker: runs until `Stop` completes and records its metrics in the registry that
/// the management listener renders.
pub type Body = for<'a> fn(
    &'a WorkerSettings,
    Stop,
    Arc<PrometheusMetrics>,
) -> Pin<Box<dyn Future<Output = Result<(), BoxError>> + Send + 'a>>;

fn log_metrics_listening(addr: std::net::SocketAddr) {
    tracing::info!(%addr, "metrics listening");
}

/// Serves `GET /metrics` of `registry` on the management address while `work` runs, and stops the
/// listener when it ends. A listener that cannot be bound fails the worker: no metrics would mean
/// no alerts.
///
/// # Errors
///
/// The error of the bind, or the error of `work`.
pub(crate) async fn with_metrics<F>(
    management: Management,
    registry: Arc<PrometheusMetrics>,
    work: F,
) -> Result<(), BoxError>
where
    F: Future<Output = Result<(), BoxError>>,
{
    let listener = serve::bind(management.host, management.port).await?;
    log_metrics_listening(listener.local_addr()?);
    let (stop, stopping) = watch::channel(false);
    let server = serve::spawn_server(
        listener,
        telemetry::management_router(registry),
        serve::MANAGEMENT_HEADER_READ_TIMEOUT,
        None,
        stopping,
    );
    let outcome = work.await;
    stop.send_replace(true);
    drop(tokio::time::timeout(MANAGEMENT_GRACE, server).await);
    outcome
}

/// The sampler of the gauges of `pool`, writing to `metrics`.
fn pool_sampler(metrics: &Arc<PrometheusMetrics>, pool: &PgPool) -> Sampler {
    Sampler::new(Arc::<PrometheusMetrics>::clone(metrics), SAMPLE_INTERVAL)
        .with_pool(Arc::new(PgPoolProbe::new(pool.clone())))
}

/// Runs `sampler` until the returned task is aborted.
fn spawn_sampler(sampler: Sampler) -> JoinHandle<()> {
    tokio::spawn(async move { sampler.run(std::future::pending::<()>()).await })
}

/// Samples the gauges of `pool` into `metrics` until the returned task is aborted.
pub(crate) fn sample_pool(metrics: &Arc<PrometheusMetrics>, pool: &PgPool) -> JoinHandle<()> {
    spawn_sampler(pool_sampler(metrics, pool))
}

/// Samples the gauges of `pool` and the backlogs that `probe` reads until the returned task is
/// aborted.
pub(crate) fn sample_consumer(
    metrics: &Arc<PrometheusMetrics>,
    pool: &PgPool,
    probe: Arc<dyn ConsumerBacklogProbe>,
) -> JoinHandle<()> {
    let clock = Arc::new(SystemClock);
    spawn_sampler(pool_sampler(metrics, pool).with_consumer_backlog(probe, clock))
}

fn log_failed(name: &str, error: &BoxError) {
    tracing::error!(command = name, error = %error, "worker failed");
}

async fn frame(settings: &WorkerSettings, body: Body) -> Result<(), BoxError> {
    let signals = Signals::install()?;
    let stop: Stop = Box::pin(async move { log_signal(signals.received().await) });
    let registry = Arc::new(PrometheusMetrics::new());
    with_metrics(
        settings.management,
        Arc::clone(&registry),
        body(settings, stop, registry),
    )
    .await
}

fn start(settings: &WorkerSettings, body: Body) -> Result<(), BoxError> {
    telemetry::init(&settings.log_level, std::io::stdout)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let outcome = runtime.block_on(frame(settings, body));
    runtime.shutdown_timeout(Duration::from_secs(1));
    outcome
}

/// Runs `body` as the worker `name` and returns its exit status.
pub fn run(settings: &WorkerSettings, name: &'static str, body: Body) -> ExitCode {
    match start(settings, body) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log_failed(name, &error);
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
