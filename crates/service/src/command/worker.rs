//! The frame of the long-running worker commands: logging, a runtime, SIGTERM and SIGINT.
//!
//! A worker gets a `Stop` future that completes on the first signal and ends its loop at the next
//! safe point; the frame returns 0 when the loop ended and 1 when it failed (an entry `<name> failed`
//! says why).

use std::future::Future;
use std::pin::Pin;
use std::process::ExitCode;

use shared_domain::BoxError;

use crate::command::serve::{Signals, log_signal};
use crate::config::WorkerSettings;
use crate::telemetry;

/// Completes when the worker must stop.
pub type Stop = Pin<Box<dyn Future<Output = ()> + Send>>;

/// The body of a worker: runs until `Stop` completes.
pub type Body = for<'a> fn(
    &'a WorkerSettings,
    Stop,
) -> Pin<Box<dyn Future<Output = Result<(), BoxError>> + Send + 'a>>;

fn log_failed(name: &str, error: &BoxError) {
    tracing::error!(command = name, error = %error, "worker failed");
}

async fn frame(settings: &WorkerSettings, body: Body) -> Result<(), BoxError> {
    let signals = Signals::install()?;
    let stop: Stop = Box::pin(async move { log_signal(signals.received().await) });
    body(settings, stop).await
}

fn start(settings: &WorkerSettings, body: Body) -> Result<(), BoxError> {
    telemetry::init(&settings.log_level, std::io::stdout)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let outcome = runtime.block_on(frame(settings, body));
    runtime.shutdown_timeout(std::time::Duration::from_secs(1));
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
