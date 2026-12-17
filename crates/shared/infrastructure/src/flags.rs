//! The feature-flag adapter: `OpenFeature`'s OFREP provider against the GO Feature Flag relay.
//!
//! Evaluation never fails. A flag the relay cannot answer within the timeout (relay down, slow,
//! unknown flag, malformed answer) takes the default of the caller, and a service without a relay
//! URL gives every flag its default.

use std::time::Duration;

use open_feature::EvaluationContext;
use open_feature::provider::FeatureProvider as _;
use open_feature_ofrep::{OfrepOptions, OfrepProvider};
use shared_domain::port::flags::FlagEvaluator;

/// How to reach the relay.
#[derive(Debug, Clone)]
pub struct FlagsSettings {
    /// The base URL of the OFREP relay; every flag takes its default when `None`.
    pub ofrep_url: Option<String>,
    /// The longest one evaluation may take, the connection included.
    pub timeout: Duration,
}

/// The flag evaluator over the relay.
#[derive(Debug)]
pub struct OfrepFlags {
    provider: Option<OfrepProvider>,
    timeout: Duration,
}

impl OfrepFlags {
    /// The evaluator of `settings`. A relay URL that the provider rejects is logged and then treated
    /// as no relay: a bad flag setting never stops the service.
    pub async fn new(settings: &FlagsSettings) -> Self {
        let provider = match settings.ofrep_url.as_deref() {
            Some(url) => provider(url, settings.timeout).await,
            None => None,
        };
        Self {
            provider,
            timeout: settings.timeout,
        }
    }

    async fn resolve(&self, key: &str, default: bool) -> bool {
        let Some(provider) = &self.provider else {
            return default;
        };
        let answered = tokio::time::timeout(
            self.timeout,
            provider.resolve_bool_value(key, &EvaluationContext::default()),
        )
        .await;
        match answered {
            Ok(Ok(details)) => details.value,
            _ => default,
        }
    }
}

async fn provider(url: &str, timeout: Duration) -> Option<OfrepProvider> {
    let options = OfrepOptions {
        base_url: url.trim_end_matches('/').to_owned(),
        connect_timeout: timeout,
        ..OfrepOptions::default()
    };
    match OfrepProvider::new(options).await {
        Ok(provider) => Some(provider),
        Err(error) => {
            warn_unusable(&error);
            None
        }
    }
}

fn warn_unusable(error: &dyn std::fmt::Display) {
    tracing::warn!(%error, "feature-flag relay unusable, every flag takes its default");
}

#[async_trait::async_trait]
impl FlagEvaluator for OfrepFlags {
    async fn evaluate(&self, key: &str, default: bool) -> bool {
        self.resolve(key, default).await
    }
}

#[cfg(test)]
mod tests;
