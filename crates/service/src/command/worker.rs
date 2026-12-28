//! The frame of the long-running worker commands: logging, a runtime, SIGTERM and SIGINT, the
//! metrics listener and the removal of old rows.
//!
//! A worker gets a `Stop` future that completes on the first signal and ends its loop at the next
//! safe point; the frame returns 0 when the loop ended and 1 when it failed.

use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use shared_domain::BoxError;
use shared_infrastructure::kafka::KafkaSettings;
use shared_infrastructure::telemetry::prometheus::PrometheusMetrics;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::cli::ServeArgs;
use crate::command::serve::{self, Signals, log_signal};
use crate::config::{Config, ConfigErrors};
use crate::http::metrics::management_router;
use crate::telemetry;

/// Time the management listener gets to finish its last scrape once the worker has stopped.
const MANAGEMENT_GRACE: Duration = Duration::from_secs(1);

/// How often old rows are removed.
pub(crate) const PURGE_INTERVAL: Duration = Duration::from_secs(300);

/// The most rows one delete takes, so that it holds its locks briefly.
pub(crate) const PURGE_BATCH: u32 = 1_000;

/// The most deletes of one round; what is left waits for the next one.
const PURGE_ROUND: u32 = 10;

/// Completes when the worker must stop.
pub(crate) type Stop = Pin<Box<dyn Future<Output = ()> + Send>>;

/// What the body of a worker returns.
pub(crate) type Work<'a> = Pin<Box<dyn Future<Output = Result<(), BoxError>> + Send + 'a>>;

/// The body of a worker: runs until `Stop` completes and records its metrics in the registry that
/// the management listener renders.
pub(crate) type Body =
    for<'a> fn(&'a Config, &'a KafkaSettings, Stop, Arc<PrometheusMetrics>) -> Work<'a>;

/// The configuration of a worker: that of the service, with brokers.
///
/// # Errors
///
/// Every problem of the configuration, or the missing `KAFKA_BOOTSTRAP_SERVERS`.
pub(crate) fn settings(args: ServeArgs) -> Result<(Config, KafkaSettings), ConfigErrors> {
    let config = Config::from_args(args)?;
    let kafka = config
        .messaging
        .kafka
        .clone()
        .ok_or_else(ConfigErrors::kafka_required)?;
    Ok((config, kafka))
}

fn log_metrics_listening(addr: SocketAddr) {
    tracing::info!(%addr, "metrics listening");
}

fn log_purge_failed(error: &sqlx::Error) {
    tracing::warn!(error = %error, "old rows could not be removed");
}

/// Deletes batches until one is not full, a batch fails or the round is used up.
async fn purge_round<F, D>(delete: &F)
where
    F: Fn(u32) -> D + Sync,
    D: Future<Output = Result<u64, sqlx::Error>> + Send,
{
    for _ in 0..PURGE_ROUND {
        match delete(PURGE_BATCH).await {
            Ok(removed) if removed >= u64::from(PURGE_BATCH) => {}
            Ok(_) => return,
            Err(error) => return log_purge_failed(&error),
        }
    }
}

/// Runs a round of `delete` at once and then every [`PURGE_INTERVAL`], until the task is aborted.
pub(crate) fn spawn_purge<F, D>(delete: F) -> JoinHandle<()>
where
    F: Fn(u32) -> D + Send + Sync + 'static,
    D: Future<Output = Result<u64, sqlx::Error>> + Send,
{
    tokio::spawn(async move {
        loop {
            purge_round(&delete).await;
            tokio::time::sleep(PURGE_INTERVAL).await;
        }
    })
}

/// Serves `GET /metrics` of `registry` on the management address while `work` runs. A listener
/// that cannot be bound fails the worker: no metrics would mean no alerts.
async fn with_metrics<F>(
    config: &Config,
    registry: Arc<PrometheusMetrics>,
    work: F,
) -> Result<(), BoxError>
where
    F: Future<Output = Result<(), BoxError>>,
{
    let listener = serve::bind(config.host, config.management_port).await?;
    log_metrics_listening(listener.local_addr()?);
    let (stop, stopping) = watch::channel(false);
    let server = serve::spawn_server(listener, management_router(registry), stopping);
    let outcome = work.await;
    stop.send_replace(true);
    drop(tokio::time::timeout(MANAGEMENT_GRACE, server).await);
    outcome
}

async fn frame(config: &Config, kafka: &KafkaSettings, body: Body) -> Result<(), BoxError> {
    let signals = Signals::install()?;
    let stop: Stop = Box::pin(async move { log_signal(signals.received().await) });
    let registry = Arc::new(PrometheusMetrics::new(config.build.clone()));
    let work = body(config, kafka, stop, Arc::clone(&registry));
    with_metrics(config, registry, work).await
}

fn start(config: &Config, kafka: &KafkaSettings, body: Body) -> Result<(), BoxError> {
    telemetry::init(&config.log_level, std::io::stdout)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let outcome = runtime.block_on(frame(config, kafka, body));
    runtime.shutdown_timeout(Duration::from_secs(1));
    outcome
}

fn log_failed(name: &str, error: &BoxError) {
    tracing::error!(command = name, error = %error, "worker failed");
}

/// Runs `body` as the worker `name`: 0 on a clean stop, 1 on a failure, 2 for an invalid
/// configuration.
pub(crate) fn run(args: ServeArgs, name: &'static str, body: Body) -> ExitCode {
    let (config, kafka) = match settings(args) {
        Ok(settings) => settings,
        Err(errors) => return serve::reject(&errors),
    };
    match start(&config, &kafka, body) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log_failed(name, &error);
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
