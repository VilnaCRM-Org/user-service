//! `service serve`: binds the listener, serves until SIGTERM or SIGINT and drains (AD-15).
//!
//! Every line it writes is one JSON log entry on standard output (NFR31).

use std::net::{IpAddr, SocketAddr};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ConnectInfo;
use axum::middleware::AddExtension;
use axum::serve::Listener;
use connections::{ConnectionLimit, OpenConnection};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto::Builder;
use hyper_util::server::graceful::GracefulShutdown;
use hyper_util::service::TowerToHyperService;
use tower::Layer as _;

use shared_application::metrics::sampler::{SAMPLE_INTERVAL, Sampler};
use shared_domain::{BoxError, Gauge, Metrics as _};
use shared_infrastructure::persistence::backlog::PgBacklogProbe;
use shared_infrastructure::persistence::pool::PgPoolProbe;
use shared_infrastructure::telemetry::PrometheusMetrics;
use tokio::net::{TcpListener, TcpStream};
use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::bootstrap::{self, Adapters};
use crate::config::{AppEnv, Config, ConfigErrors, ConfigProblem};
use crate::key_guard::{KeyChanged, KeyGuard};
use crate::telemetry;

mod connections;

/// Time the runtime gets to drop what is left after a forced shutdown.
const FORCED_EXIT_LIMIT: Duration = Duration::from_secs(1);

/// Level filter of the report of an invalid configuration: `LOG_LEVEL` is not known then.
const REPORT_LOG_LEVEL: &str = "info";

/// The most bytes a connection buffers while it reads, which bounds the request head: a longer
/// one is answered 431.
const MAX_BUFFERED_BYTES: usize = 64 * 1024;

const IMPLICIT_GRANT_IGNORED: &str =
    "OAUTH_ENABLE_IMPLICIT_GRANT is ignored: the server has no implicit grant";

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

fn log_ignored_implicit_grant() {
    tracing::warn!("{IMPLICIT_GRANT_IGNORED}");
}

/// Tells an operator who switched the implicit grant on that the server has none.
fn warn_of_ignored_implicit_grant(enabled: bool) {
    enabled.then(log_ignored_implicit_grant);
}

pub(crate) fn log_signal(name: &str) {
    tracing::info!(signal = name, "shutdown signal received");
}

fn log_key_changed(changed: KeyChanged) {
    tracing::error!(key = changed.0, "a key changed, shutting down");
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

/// Time a client gets to send the head of a request to the management listener.
pub(crate) const MANAGEMENT_HEADER_READ_TIMEOUT: Duration = Duration::from_secs(10);

/// Serves `router` on `listener` until the stop flag is set, then lets the open connections
/// finish. A connection that has not sent a complete request head within `header_read_timeout` is
/// closed, so a client that trickles header lines cannot hold it open. With a `limit`, no
/// connection is accepted while it is reached.
pub(crate) fn spawn_server(
    listener: TcpListener,
    router: axum::Router,
    header_read_timeout: Duration,
    limit: Option<ConnectionLimit>,
    stopping: watch::Receiver<bool>,
) -> JoinHandle<std::io::Result<()>> {
    tokio::spawn(accept_until_stopped(
        listener,
        router,
        header_read_timeout,
        limit,
        stopping,
    ))
}

/// The next connection, once the limit has a place for it.
async fn next_connection(
    listener: &mut TcpListener,
    limit: Option<&ConnectionLimit>,
) -> (Option<OpenConnection>, TcpStream, SocketAddr) {
    let place = match limit {
        Some(limit) => limit.place().await.map(|place| (limit, place)),
        None => None,
    };
    let (stream, peer) = Listener::accept(listener).await;
    let open = place.map(|(limit, place)| limit.opened(place));
    (open, stream, peer)
}

async fn accept_until_stopped(
    mut listener: TcpListener,
    router: axum::Router,
    header_read_timeout: Duration,
    limit: Option<ConnectionLimit>,
    stopping: watch::Receiver<bool>,
) -> std::io::Result<()> {
    // HTTP/1 only: the gateway speaks HTTP/1.1 to the service, and sniffing for the HTTP/2 preface
    // would wait on a client that sends part of it without the header-read timer.
    let mut builder = Builder::new(TokioExecutor::new()).http1_only();
    builder
        .http1()
        .timer(TokioTimer::new())
        .header_read_timeout(header_read_timeout)
        .max_buf_size(MAX_BUFFERED_BYTES);
    let graceful = GracefulShutdown::new();
    let stop = stopped(stopping);
    tokio::pin!(stop);
    loop {
        tokio::select! {
            (open, stream, peer) = next_connection(&mut listener, limit.as_ref()) => {
                let service = TowerToHyperService::new(with_peer(router.clone(), peer));
                let connection = builder.serve_connection_with_upgrades(TokioIo::new(stream), service);
                let watched = graceful.watch(connection.into_owned());
                drop(tokio::spawn(async move {
                    let outcome = watched.await;
                    drop(open);
                    outcome
                }));
            }
            () = &mut stop => break,
        }
    }
    drop(listener);
    graceful.shutdown().await;
    Ok(())
}

/// The router of one connection: it knows the address of its peer for `ConnectInfo`.
fn with_peer(
    router: axum::Router,
    peer: SocketAddr,
) -> AddExtension<axum::Router, ConnectInfo<SocketAddr>> {
    axum::Extension(ConnectInfo(peer)).layer(router)
}

/// Waits for both servers to finish.
async fn drained(
    api: JoinHandle<std::io::Result<()>>,
    management: JoinHandle<std::io::Result<()>>,
) -> Result<(), BoxError> {
    let (api_result, management_result) = tokio::try_join!(api, management)?;
    api_result?;
    management_result?;
    Ok(())
}

/// The sampler of the gauges that are read, not counted: the database pool, and the backlogs of
/// the outbox and of the mail deliveries, all read from the pool of the adapters;
/// the daily limit of the sign-up mails is set once, next to the count that it limits.
pub(crate) fn sampler(adapters: &Adapters, config: &Config) -> Sampler {
    adapters.metrics.set(
        Gauge::SignupMailDailyLimit,
        f64::from(config.limits.signup_mail_daily_limit),
    );
    Sampler::new(
        Arc::<PrometheusMetrics>::clone(&adapters.metrics),
        SAMPLE_INTERVAL,
    )
    .with_pool(Arc::new(PgPoolProbe::new(adapters.pool.clone())))
    .with_backlog(Arc::new(PgBacklogProbe::new(
        adapters.pool.clone(),
        Arc::clone(&adapters.clock),
    )))
}

/// Samples until the stop flag is set.
async fn sample_until(sampler: Sampler, stopping: watch::Receiver<bool>) {
    sampler.run(stopped(stopping)).await;
}

/// Waits for the reason to stop: a signal, or a key that has changed.
async fn stop_cause(signals: Signals, guard: KeyGuard) -> Result<(), KeyChanged> {
    tokio::select! {
        name = signals.received() => { log_signal(name); Ok(()) }
        changed = guard.changed() => { log_key_changed(changed); Err(changed) }
    }
}

/// Wires the application, binds both listeners, serves and drains. Nothing here contacts a
/// dependency.
async fn serve(config: &Config) -> Result<Shutdown, BoxError> {
    let signals = Signals::install()?;
    let adapters = Adapters::connect(config)?;
    let registry = Arc::clone(&adapters.metrics);
    let sampler = sampler(&adapters, config);
    let guard = KeyGuard::new(adapters.pool.clone(), config);
    let (router, pending_stores) = bootstrap::draining_router(adapters, config)?;
    let listener = bind(config.host, config.port).await?;
    let management = bind(config.host, config.management_port).await?;
    log_listening(
        listener.local_addr()?,
        management.local_addr()?,
        mode(config.app_env),
    );
    let (stop, stopping) = watch::channel(false);
    drop(tokio::spawn(sample_until(sampler, stopping.clone())));
    let api = spawn_server(
        listener,
        router,
        config.header_read_timeout,
        Some(ConnectionLimit::of_api(config, &registry)),
        stopping.clone(),
    );
    let managed = spawn_server(
        management,
        telemetry::management_router(registry),
        MANAGEMENT_HEADER_READ_TIMEOUT,
        None,
        stopping,
    );
    let stopped_by = stop_cause(signals, guard).await;
    stop.send_replace(true);
    // The stores of the password-reset requests that were answered are drained after the
    // connections, within the same grace period.
    let finished = async {
        drained(api, managed).await?;
        pending_stores.drain().await;
        Ok::<_, BoxError>(())
    };
    match tokio::time::timeout(config.shutdown_grace_period, finished).await {
        Ok(drained) => {
            drained?;
            log_stopped();
            stopped_by?;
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
    warn_of_ignored_implicit_grant(config.auth.oauth_enable_implicit_grant);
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

#[cfg(test)]
mod tests;
