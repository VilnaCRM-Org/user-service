//! The rate limiter: the buckets of the limiters, and the gate that decides whether a request may
//! pass.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use shared_domain::Clock;
use shared_domain::port::kv::KeyValueError;
use shared_domain::port::rate_limit::{BucketSpec, Rejection, TokenBucketStore};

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

    /// Takes a token for each target in order and stops at the first that is refused: the targets
    /// after it keep their tokens, the ones before it keep theirs taken. The store takes the
    /// buckets in ordered scripts of at most 16 keys; each script is atomic on its own, the
    /// sequence is not, and a request of up to 16 buckets is one round trip.
    pub async fn consume_all(&self, targets: &[Target]) -> Verdict {
        let mut buckets = Vec::with_capacity(targets.len());
        let mut misconfigured_at = None;
        for target in targets {
            let Some(spec) = self.limits.get(target.limiter) else {
                misconfigured_at = Some(target.limiter);
                break;
            };
            buckets.push((storage_key(target), *spec));
        }
        if !buckets.is_empty() {
            let answer = self
                .store
                .consume_in_order(&buckets, self.clock.now())
                .await;
            let verdict = verdict_of(targets, answer);
            if verdict != Verdict::Allowed {
                return verdict;
            }
        }
        misconfigured_at.map_or(Verdict::Allowed, misconfigured)
    }

    async fn consume(&self, target: &Target) -> Verdict {
        self.consume_all(std::slice::from_ref(target)).await
    }
}

/// A limiter without a limit: logged, and the request is not served.
fn misconfigured(limiter: &str) -> Verdict {
    tracing::error!(limiter, "a rate limiter has no limit");
    Verdict::Unavailable {
        retry_after: MISCONFIGURED_RETRY,
    }
}

/// What the answer of the store means for the `targets` that were asked, in order.
fn verdict_of(targets: &[Target], answer: Result<Option<Rejection>, KeyValueError>) -> Verdict {
    match answer {
        Ok(None) => Verdict::Allowed,
        Ok(Some(Rejection { index, retry_after })) => Verdict::Limited {
            limiter: targets.get(index).map_or("", |target| target.limiter),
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
        let mut immediate = self.endpoint_targets(facts, &mutations).await;
        let global = Target::ip(
            rest::global_limiter(self.callers.is_authenticated(facts)),
            facts.client_ip,
        );
        if graphql::has_deferred_targets(&mutations) {
            return self.with_deferred(&immediate, &mutations, &global).await;
        }
        // Nothing waits for a lookup, so the global bucket follows the endpoint buckets in the same
        // sequence; it is still left alone when an endpoint bucket refuses.
        immediate.push(global);
        self.limiter.consume_all(&immediate).await
    }

    /// The buckets of a request whose per-user targets wait for a lookup: the endpoint buckets,
    /// then the user buckets once the lookup is done, then the global bucket, each only when the
    /// ones before it gave a token.
    async fn with_deferred(
        &self,
        immediate: &[Target],
        mutations: &[graphql::Invocation],
        global: &Target,
    ) -> Verdict {
        let verdict = self.limiter.consume_all(immediate).await;
        if verdict != Verdict::Allowed {
            return verdict;
        }
        let deferred = graphql::deferred_targets(self.sessions.as_ref(), mutations).await;
        let verdict = self.limiter.consume_all(&deferred).await;
        if verdict != Verdict::Allowed {
            return verdict;
        }
        self.limiter.consume(global).await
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
