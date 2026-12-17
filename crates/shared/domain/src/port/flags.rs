//! Feature-flag port. Evaluation never fails: a relay that is down or slow gives the default.

/// Evaluates boolean feature flags.
#[async_trait::async_trait]
pub trait FlagEvaluator: std::fmt::Debug + Send + Sync {
    /// The value of the flag `key`, or `default` when the flag is unknown or cannot be evaluated.
    async fn evaluate(&self, key: &str, default: bool) -> bool;
}
