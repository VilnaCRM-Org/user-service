//! The feature-flag adapter: `OpenFeature`'s OFREP provider against a GO Feature Flag relay (`FEATURE_FLAGS_OFREP_URL`).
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
    /// Who an evaluation is for when the caller names nobody: the service.
    pub targeting_key: String,
}

/// The flag evaluator over the relay.
#[derive(Debug)]
pub struct OfrepFeatureFlags {
    provider: Option<OfrepProvider>,
    timeout: Duration,
    targeting_key: String,
}

impl OfrepFeatureFlags {
    /// The evaluator of `settings`. A relay URL that the provider rejects is logged and then treated
    /// as no relay: a bad flag setting never stops the service.
    pub async fn new(settings: &FlagsSettings) -> Self {
        let provider = match settings.ofrep_url.as_deref() {
            Some(url) => provider(url).await,
            None => None,
        };
        Self {
            provider,
            timeout: settings.timeout,
            targeting_key: settings.targeting_key.clone(),
        }
    }

    async fn resolve(&self, key: &str, targeting_key: &str, default: bool) -> bool {
        let Some(provider) = &self.provider else {
            return default;
        };
        let context = EvaluationContext::default().with_targeting_key(targeting_key);
        let answered =
            tokio::time::timeout(self.timeout, provider.resolve_bool_value(key, &context)).await;
        match answered {
            Ok(Ok(details)) => details.value,
            _ => default,
        }
    }
}

async fn provider(url: &str) -> Option<OfrepProvider> {
    let options = OfrepOptions {
        base_url: url.trim_end_matches('/').to_owned(),
        ..OfrepOptions::default()
    };
    // The error of the client can repeat the URL, which is never logged.
    let created = OfrepProvider::new(options).await;
    created.map_or_else(|_shows_the_url| warn_unusable(), Some)
}

fn warn_unusable() -> Option<OfrepProvider> {
    tracing::warn!("feature-flag relay unusable, every flag takes its default");
    None
}

#[async_trait::async_trait]
impl FlagEvaluator for OfrepFeatureFlags {
    async fn evaluate(&self, key: &str, default: bool) -> bool {
        self.resolve(key, &self.targeting_key, default).await
    }

    async fn evaluate_for(&self, key: &str, targeting_key: &str, default: bool) -> bool {
        self.resolve(key, targeting_key, default).await
    }
}

#[cfg(test)]
mod tests;
