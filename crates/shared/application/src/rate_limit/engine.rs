//! The rate limiter: the buckets of the limiters, and the gate that decides whether a request may
//! pass.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use shared_domain::Clock;
use shared_domain::port::kv::KeyValueError;
use shared_domain::port::rate_limit::{BucketSpec, Consumption, TokenBucketStore};

use super::catalogue::LIMITERS;
use super::graphql;
use super::request::{Callers, PendingSessions, RequestFacts};
use super::rest;
use super::target::Target;

/// The wait that a client is told when the engine itself is misconfigured.
const MISCONFIGURED_RETRY: Duration = Duration::from_secs(1);

/// A limiter of the catalogue has no limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the rate limiter {0} has no limit")]
pub struct MissingLimit(pub &'static str);

/// What the gate decided about a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Every limiter that applies gave a token.
    Allowed,
    /// The bucket of `limiter` is empty.
    Limited {
        /// The limiter that refused.
        limiter: &'static str,
        /// The time until a token is back.
        retry_after: Duration,
    },
    /// The buckets cannot be reached (or a limiter has no limit): the request is not served.
    Unavailable {
        /// The time to wait before the next try.
        retry_after: Duration,
    },
}

/// The buckets of the limiters, over a shared store.
#[derive(Debug)]
pub struct RateLimiter {
    store: Arc<dyn TokenBucketStore>,
    clock: Arc<dyn Clock>,
    limits: HashMap<&'static str, BucketSpec>,
}

impl RateLimiter {
    /// A limiter over `store`; `limits` has the bucket of each limiter of the catalogue.
    ///
    /// # Errors
    ///
    /// [`MissingLimit`] for the first limiter of the catalogue that `limits` lacks.
    pub fn new(
        store: Arc<dyn TokenBucketStore>,
        clock: Arc<dyn Clock>,
        limits: HashMap<&'static str, BucketSpec>,
    ) -> Result<Self, MissingLimit> {
        if let Some(missing) = LIMITERS
            .iter()
            .find(|limiter| !limits.contains_key(limiter.name))
        {
            return Err(MissingLimit(missing.name));
        }
        Ok(Self {
            store,
            clock,
            limits,
        })
    }

    /// Takes a token for each target in turn and stops at the first that is refused.
    async fn consume_all(&self, targets: &[Target]) -> Verdict {
        for target in targets {
            let verdict = self.consume(target).await;
            if verdict != Verdict::Allowed {
                return verdict;
            }
        }
        Verdict::Allowed
    }

    async fn consume(&self, target: &Target) -> Verdict {
        let Some(spec) = self.limits.get(target.limiter) else {
            return misconfigured(target.limiter);
        };
        let answer = self
            .store
            .consume(&storage_key(target), *spec, self.clock.now())
            .await;
        verdict_of(target.limiter, answer)
    }
}

/// A limiter without a limit: logged, and the request is not served.
fn misconfigured(limiter: &str) -> Verdict {
    tracing::error!(limiter, "a rate limiter has no limit");
    Verdict::Unavailable {
        retry_after: MISCONFIGURED_RETRY,
    }
}

/// What the answer of the store means for a request of `limiter`.
const fn verdict_of(limiter: &'static str, answer: Result<Consumption, KeyValueError>) -> Verdict {
    match answer {
        Ok(Consumption::Accepted) => Verdict::Allowed,
        Ok(Consumption::Rejected { retry_after }) => Verdict::Limited {
            limiter,
            retry_after,
        },
        Err(KeyValueError::Unavailable { retry_after }) => Verdict::Unavailable { retry_after },
    }
}

/// The key of the bucket: the limiter and what it counts. The store keeps it hashed, so an
/// address or an e-mail never rests in it in the clear.
fn storage_key(target: &Target) -> String {
    format!("{}:{}", target.limiter, target.key)
}

/// Decides for every request below `/api/` whether it may pass.
#[derive(Debug)]
pub struct RateLimitGate {
    limiter: RateLimiter,
    callers: Callers,
    sessions: Arc<dyn PendingSessions>,
}

impl RateLimitGate {
    /// A gate that takes its tokens from `limiter`, knows the callers through `callers` and the
    /// users of pending two-factor sessions through `sessions`.
    #[must_use]
    pub fn new(limiter: RateLimiter, callers: Callers, sessions: Arc<dyn PendingSessions>) -> Self {
        Self {
            limiter,
            callers,
            sessions,
        }
    }

    /// Takes the tokens of a request: the limiters of its endpoint, then those that wait for a
    /// lookup (the user of a pending two-factor session), then the global limiter of its caller.
    pub async fn check(&self, facts: &RequestFacts<'_>) -> Verdict {
        if !rest::is_api_path(&facts.decoded_path()) {
            return Verdict::Allowed;
        }
        let mutations = graphql::mutations(facts);
        let immediate = self.endpoint_targets(facts, &mutations).await;
        let verdict = self.limiter.consume_all(&immediate).await;
        if verdict != Verdict::Allowed {
            return verdict;
        }
        let deferred = graphql::deferred_targets(self.sessions.as_ref(), &mutations).await;
        let verdict = self.limiter.consume_all(&deferred).await;
        if verdict != Verdict::Allowed {
            return verdict;
        }
        let global = rest::global_limiter(self.callers.is_authenticated(facts));
        self.limiter
            .consume(&Target::ip(global, facts.client_ip))
            .await
    }

    async fn endpoint_targets(
        &self,
        facts: &RequestFacts<'_>,
        mutations: &[graphql::Invocation],
    ) -> Vec<Target> {
        let mut targets =
            rest::endpoint_targets(facts, &self.callers, self.sessions.as_ref()).await;
        targets.extend(graphql::targets(facts, &self.callers, mutations));
        targets.extend(rest::avatar(facts, &self.callers));
        targets
    }
}

#[cfg(test)]
mod tests;
