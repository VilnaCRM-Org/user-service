//! The heartbeat file of a worker loop: the loop touches it once per round, and
//! `service healthcheck --worker` fails when it is older than the limit.

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use shared_domain::Clock;
use shared_domain::port::messaging::Heartbeat;

/// A heartbeat that sets the modification time of a file to the time of the clock.
#[derive(Debug)]
pub struct FileHeartbeat {
    path: PathBuf,
    clock: Arc<dyn Clock>,
}

impl FileHeartbeat {
    /// The heartbeat of `path`; the file is created by the first beat.
    #[must_use]
    pub fn new(path: PathBuf, clock: Arc<dyn Clock>) -> Self {
        Self { path, clock }
    }

    fn touch(&self) -> std::io::Result<()> {
        OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(&self.path)?
            .set_modified(self.clock.now())
    }
}

fn log_failed(error: &std::io::Error) {
    tracing::warn!(error = %error, "the heartbeat file could not be touched");
}

impl Heartbeat for FileHeartbeat {
    fn beat(&self) {
        self.touch().unwrap_or_else(|error| log_failed(&error));
    }
}

/// How long ago the file at `path` was touched, as of `now`. `None` when the file does not exist
/// or its time cannot be read; zero when the file is dated after `now`.
#[must_use]
pub fn age(path: &Path, now: SystemTime) -> Option<Duration> {
    let modified = std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()?;
    Some(now.duration_since(modified).unwrap_or_default())
}

/// Whether the file at `path` was touched within `max_age` of `now`.
#[must_use]
pub fn is_alive(path: &Path, max_age: Duration, now: SystemTime) -> bool {
    age(path, now).is_some_and(|age| age <= max_age)
}

#[cfg(test)]
mod tests;
