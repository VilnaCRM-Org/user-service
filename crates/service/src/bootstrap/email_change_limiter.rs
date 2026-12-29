//! The limits of the requested address changes, over the token buckets of the rate limiters.
//!
//! The middleware cannot tell an address change from another update without reading its body, so the
//! handler of the update takes these tokens: one of the bucket that the sign-ups of the same client
//! use, and then one of the account, which a busy network must not use up.

use std::sync::Arc;

use shared_application::rate_limit::catalogue::{EMAIL_CHANGE_USER, SIGNUP_MAIL_IP};
use shared_application::rate_limit::{MissingLimit, RateLimiter, Target, Verdict};
use shared_domain::port::rate_limit::TokenBucketStore;
use shared_domain::{Clock, Counter, Label, Metrics};
use user_domain::confirmation::{MailLimitScope, SignupMailLimitReached};
use user_domain::profile::{EmailChangeLimiter, EmailChangeRefusal};

use crate::config::limits::RateLimitsSettings;
use crate::http::rate_limit::limits;

/// Counts the address changes of an account and of a client; without buckets every one passes, as
/// for the gate.
#[derive(Debug)]
struct BucketEmailChangeLimiter {
    limiter: Option<RateLimiter>,
    metrics: Arc<dyn Metrics>,
}

/// The limiter of the address changes over `store`, with the limits of `settings`.
///
/// # Errors
///
/// [`MissingLimit`] when there are buckets and `settings` lacks a limit.
pub(super) fn limiter(
    store: Option<&Arc<dyn TokenBucketStore>>,
    settings: &RateLimitsSettings,
    clock: &Arc<dyn Clock>,
    metrics: Arc<dyn Metrics>,
) -> Result<Arc<dyn EmailChangeLimiter>, MissingLimit> {
    let limiter = store
        .map(|store| RateLimiter::new(Arc::clone(store), Arc::clone(clock), limits(settings)))
        .transpose()?;
    Ok(Arc::new(BucketEmailChangeLimiter { limiter, metrics }))
}

#[async_trait::async_trait]
impl EmailChangeLimiter for BucketEmailChangeLimiter {
    async fn admit(&self, user_id: &str, client_address: &str) -> Result<(), EmailChangeRefusal> {
        let Some(limiter) = &self.limiter else {
            return Ok(());
        };
        let targets = [
            Target::ip(SIGNUP_MAIL_IP, client_address),
            Target::user(EMAIL_CHANGE_USER, user_id),
        ];
        match limiter.consume_all(&targets).await {
            Verdict::Allowed => Ok(()),
            Verdict::Limited {
                limiter,
                retry_after,
            } => {
                self.metrics
                    .increment(Counter::RateLimitRejections, &[(Label::Limiter, limiter)]);
                let scope = if limiter == EMAIL_CHANGE_USER {
                    MailLimitScope::Account
                } else {
                    MailLimitScope::Client
                };
                Err(SignupMailLimitReached { scope, retry_after }.into())
            }
            Verdict::Unavailable { retry_after } => {
                self.metrics.increment(Counter::RateLimitStoreFailures, &[]);
                Err(EmailChangeRefusal::Unavailable { retry_after })
            }
        }
    }
}

#[cfg(test)]
mod tests;
