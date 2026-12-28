//! `service serve`: binds the listener, serves until SIGTERM or SIGINT and drains (AD-15).
//!
//! Every line it writes is one JSON log entry on standard output (NFR31).

use std::net::{IpAddr, SocketAddr};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use shared_application::metrics::sampler::{SAMPLE_INTERVAL, Sampler};
use shared_domain::BoxError;
use shared_infrastructure::telemetry::prometheus::PrometheusMetrics;
use tokio::net::TcpListener;
use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::bootstrap::{self, Adapters, Background};
use crate::config::{AppEnv, Config, ConfigErrors, ConfigProblem};
use crate::http::metrics::management_router;
use crate::telemetry;

/// Time the runtime gets to drop what is left after a forced shutdown.
const FORCED_EXIT_LIMIT: Duration = Duration::from_secs(1);

/// Level filter of the report of an invalid configuration: `LOG_LEVEL` is not known then.
const REPORT_LOG_LEVEL: &str = "info";

/// How the server stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shutdown {
    /// Every connection finished within the grace period.
    Drained,
    /// The grace period ended with a connection still open.
    Forced,
}

/// The handlers of SIGTERM and SIGINT. They are installed before the `listening` entry is
/// written, so a signal sent as soon as that entry is read is never lost.
pub(crate) struct Signals {
    terminate: Signal,
    interrupt: Signal,
}

impl Signals {
    pub(crate) fn install() -> std::io::Result<Self> {
        Ok(Self {
            terminate: signal(SignalKind::terminate())?,
            interrupt: signal(SignalKind::interrupt())?,
        })
    }

    /// Waits for the first signal and names it.
    pub(crate) async fn received(mut self) -> &'static str {
        tokio::select! {
            _ = self.terminate.recv() => "SIGTERM",
            _ = self.interrupt.recv() => "SIGINT",
        }
    }
}

/// The mode of FR1 as it is written in `APP_ENV`.
const fn mode(app_env: AppEnv) -> &'static str {
    match app_env {
        AppEnv::Dev => "dev",
        AppEnv::Test => "test",
        AppEnv::Prod => "prod",
    }
}

fn log_listening(addr: SocketAddr, management_addr: SocketAddr, env: &str) {
    tracing::info!(%addr, %management_addr, env, version = env!("CARGO_PKG_VERSION"), "listening");
}

pub(crate) fn log_signal(name: &str) {
    tracing::info!(signal = name, "shutdown signal received");
}

fn log_forced(grace_period: Duration) {
    tracing::warn!(?grace_period, "grace period elapsed, forcing shutdown");
}

fn log_stopped() {
    tracing::info!("stopped");
}

fn log_invalid(problem: &ConfigProblem) {
    tracing::error!(variable = problem.variable, reason = %problem.reason, "invalid configuration");
}

fn log_failed(error: &BoxError) {
    tracing::error!(error = %error, "serve failed");
}

/// Completes when the stop flag is set; the graceful shutdown of the server waits for it.
async fn stopped(mut stopping: watch::Receiver<bool>) {
    drop(stopping.wait_for(|stopping| *stopping).await);
}

#[expect(
    clippy::disallowed_methods,
    reason = "the serve command owns the listening socket"
)]
pub(crate) async fn bind(host: IpAddr, port: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind((host, port)).await
}

/// Serves `router` on `listener` until the stop flag is set, then lets the open connections
/// finish.
pub(crate) fn spawn_server(
    listener: TcpListener,
    router: Router,
    stopping: watch::Receiver<bool>,
) -> JoinHandle<std::io::Result<()>> {
    let server = axum::serve(listener, router).with_graceful_shutdown(stopped(stopping));
    tokio::spawn(async move { server.await })
}

/// Waits for both servers to finish.
async fn drained(
    api: JoinHandle<std::io::Result<()>>,
    management: JoinHandle<std::io::Result<()>>,
) -> Result<(), BoxError> {
    let (api, management) = tokio::try_join!(api, management)?;
    api?;
    management?;
    Ok(())
}

/// Starts the broker monitor and the sampler of the outbox backlog, when they are wired. Both only
/// read, so they are aborted at shutdown.
fn start_background(
    background: Background,
    registry: &Arc<PrometheusMetrics>,
    stopping: &watch::Receiver<bool>,
) -> Vec<JoinHandle<()>> {
    let mut tasks = Vec::new();
    if let Some(monitor) = background.monitor {
        let stop = stopped(stopping.clone());
        tasks.push(tokio::spawn(async move { monitor.run(stop).await }));
    }
    if let Some(backlog) = background.outbox_backlog {
        let metrics = Arc::<PrometheusMetrics>::clone(registry);
        let sampler = Sampler::new(metrics, SAMPLE_INTERVAL).with_outbox(backlog);
        let sampling = async move { sampler.run(std::future::pending::<()>()).await };
        tasks.push(tokio::spawn(sampling));
    }
    tasks
}

/// Wires the application, binds both listeners, serves and drains. Nothing here contacts a
/// dependency.
async fn serve(config: &Config) -> Result<Shutdown, BoxError> {
    let signals = Signals::install()?;
    let (adapters, background) = Adapters::connect(config).await?.split_background();
    let registry = Arc::clone(&adapters.metrics);
    let router = bootstrap::router(adapters, config)?;
    let listener = bind(config.host, config.port).await?;
    let management = bind(config.host, config.management_port).await?;
    log_listening(
        listener.local_addr()?,
        management.local_addr()?,
        mode(config.app_env),
    );
    let (stop, stopping) = watch::channel(false);
    let tasks = start_background(background, &registry, &stopping);
    let api = spawn_server(listener, router, stopping.clone());
    let managed = spawn_server(management, management_router(registry), stopping);
    log_signal(signals.received().await);
    stop.send_replace(true);
    let finished = drained(api, managed);
    tasks.iter().for_each(JoinHandle::abort);
    match tokio::time::timeout(config.shutdown_grace_period, finished).await {
        Ok(joined) => {
            joined?;
            log_stopped();
            Ok(Shutdown::Drained)
        }
        Err(_elapsed) => {
            log_forced(config.shutdown_grace_period);
            Ok(Shutdown::Forced)
        }
    }
}

fn start(config: &Config) -> Result<Shutdown, BoxError> {
    telemetry::init(&config.log_level, std::io::stdout)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let outcome = runtime.block_on(serve(config));
    // Connections that are still open are dropped here, within a bounded time.
    runtime.shutdown_timeout(FORCED_EXIT_LIMIT);
    outcome
}

fn failed(error: &BoxError) -> ExitCode {
    log_failed(error);
    ExitCode::FAILURE
}

/// Serves until a signal arrives: 0 when every request finished, 1 when the grace period ended
/// with a connection open or the service failed (an entry `serve failed` says why).
pub fn run(config: &Config) -> ExitCode {
    match start(config) {
        Ok(Shutdown::Drained) => ExitCode::SUCCESS,
        Ok(Shutdown::Forced) => ExitCode::FAILURE,
        Err(error) => failed(&error),
    }
}

fn report(errors: &ConfigErrors) -> Result<(), BoxError> {
    telemetry::init(REPORT_LOG_LEVEL, std::io::stdout)?;
    errors.problems().iter().for_each(log_invalid);
    Ok(())
}

/// Reports an invalid configuration as one JSON entry per problem and returns 2.
pub fn reject(errors: &ConfigErrors) -> ExitCode {
    drop(report(errors));
    ExitCode::from(crate::command::REJECTED)
}
