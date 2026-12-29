use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use shared_application::rate_limit::{InMemoryBuckets, MissingLimit};
use shared_domain::Clock;
use shared_domain::port::kv::KeyValueError;
use shared_domain::port::rate_limit::{BucketSpec, Consumption, TokenBucketStore};
use shared_infrastructure::telemetry::PrometheusMetrics;
use test_support::clock::FakeClock;
use user_domain::confirmation::MailLimitScope;
use user_domain::profile::{EmailChangeLimiter, EmailChangeRefusal};

use super::limiter;
use crate::cli::ServeArgs;
use crate::config::Config;
use crate::config::limits::RateLimitsSettings;

const CLIENT: &str = "203.0.113.7";

/// Buckets that never answer.
#[derive(Debug)]
struct Away;

#[async_trait]
impl TokenBucketStore for Away {
    async fn consume(
        &self,
        _key: &str,
        _spec: BucketSpec,
        _now: SystemTime,
    ) -> Result<Consumption, KeyValueError> {
        Err(KeyValueError::Unavailable {
            retry_after: Duration::from_secs(7),
        })
    }
}

fn settings() -> RateLimitsSettings {
    let mut args = ServeArgs {
        app_env: Some("test".to_owned()),
        ..ServeArgs::default()
    };
    args.database.url = Some("postgres://app:unused@127.0.0.1:1/app".to_owned());
    Config::from_args(args).unwrap().rate_limits
}

fn buckets() -> Arc<dyn TokenBucketStore> {
    Arc::new(InMemoryBuckets::new())
}

fn build(
    store: Option<&Arc<dyn TokenBucketStore>>,
    settings: &RateLimitsSettings,
) -> Result<Arc<dyn EmailChangeLimiter>, MissingLimit> {
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    limiter(store, settings, &clock, Arc::new(PrometheusMetrics::new()))
}

fn scope(refusal: EmailChangeRefusal) -> Option<MailLimitScope> {
    match refusal {
        EmailChangeRefusal::Reached(reached) => Some(reached.scope),
        EmailChangeRefusal::Unavailable { .. } => None,
    }
}

#[tokio::test]
async fn without_buckets_every_change_passes() {
    let limiter = build(None, &settings()).unwrap();

    for _ in 0..30 {
        assert_eq!(limiter.admit("ann", CLIENT).await, Ok(()));
    }
}

#[tokio::test]
async fn an_account_has_three_changes_a_day_wherever_it_asks_from() {
    let limiter = build(Some(&buckets()), &settings()).unwrap();
    for number in 1..=3 {
        let client = format!("203.0.113.{number}");
        assert_eq!(limiter.admit("ann", &client).await, Ok(()));
    }

    let refusal = limiter.admit("ann", CLIENT).await.unwrap_err();

    assert_eq!(scope(refusal), Some(MailLimitScope::Account));
    assert_eq!(limiter.admit("bob", CLIENT).await, Ok(()));
}

#[tokio::test]
async fn a_client_has_twenty_changes_a_day_with_all_its_accounts() {
    let limiter = build(Some(&buckets()), &settings()).unwrap();
    for number in 0..20 {
        let account = format!("account-{number}");
        assert_eq!(limiter.admit(&account, CLIENT).await, Ok(()));
    }

    let refusal = limiter.admit("one-more", CLIENT).await.unwrap_err();

    assert_eq!(scope(refusal), Some(MailLimitScope::Client));
    // The refusals took nothing from the account: another network still has its three changes.
    for _ in 0..3 {
        assert_eq!(limiter.admit("one-more", "198.51.100.1").await, Ok(()));
    }
}

#[tokio::test]
async fn buckets_that_do_not_answer_let_no_change_through() {
    let away: Arc<dyn TokenBucketStore> = Arc::new(Away);
    let limiter = build(Some(&away), &settings()).unwrap();

    let refusal = limiter.admit("ann", CLIENT).await.unwrap_err();

    assert_eq!(scope(refusal), None);
    assert_eq!(
        refusal,
        EmailChangeRefusal::Unavailable {
            retry_after: Duration::from_secs(7)
        }
    );
}

#[test]
fn a_configuration_without_the_limits_is_refused() {
    let error = build(Some(&buckets()), &RateLimitsSettings(Vec::new()))
        .map(|_limiter| ())
        .unwrap_err();

    assert_eq!(error, MissingLimit("global_api_anonymous"));
}
