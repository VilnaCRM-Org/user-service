//! Key material probe.

use std::path::PathBuf;

use health_check_domain::{Dependency, HealthProbe};
use shared_domain::BoxError;

/// Checks that every mounted key file can be read and is not empty.
///
/// The keys are mounted secrets: a missing or unreadable file means the service cannot sign or
/// verify tokens, which is a reason to leave the load balancer, not to restart.
#[derive(Debug, Clone)]
pub struct KeyMaterialProbe {
    files: Vec<PathBuf>,
}

impl KeyMaterialProbe {
    /// Creates a probe over `files`.
    #[must_use]
    pub const fn new(files: Vec<PathBuf>) -> Self {
        Self { files }
    }

    /// Probe logic, kept out of the `#[async_trait]` body so coverage and complexity see it.
    async fn probe(&self) -> Result<(), BoxError> {
        for file in &self.files {
            let content = tokio::fs::read(file)
                .await
                .map_err(|error| format!("{}: {error}", file.display()))?;
            if content.is_empty() {
                return Err(format!("{} is empty", file.display()).into());
            }
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl HealthProbe for KeyMaterialProbe {
    fn dependency(&self) -> Dependency {
        Dependency::KeyMaterial
    }

    async fn check(&self) -> Result<(), BoxError> {
        self.probe().await
    }
}

#[cfg(test)]
mod tests;
