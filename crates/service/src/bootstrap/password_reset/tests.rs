use std::sync::Arc;
use std::time::SystemTime;

use shared_application::rate_limit::{InMemoryBuckets, MissingLimit};
use shared_domain::Clock;
use shared_domain::port::rate_limit::TokenBucketStore;
use test_support::clock::FakeClock;
use user_domain::password_reset::Admission;

use super::limiter;
use crate::cli::ServeArgs;
use crate::config::Config;
use crate::config::limits::RateLimitsSettings;

fn config() -> Config {
    let mut args = ServeArgs {
        app_env: Some("test".to_owned()),
        ..ServeArgs::default()
    };
    args.database.url = Some("postgres://app:unused@127.0.0.1:1/app".to_owned());
    Config::from_args(args).unwrap()
}

fn clock() -> Arc<dyn Clock> {
    Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH))
}

#[tokio::test]
async fn without_buckets_every_request_passes() {
    let limiter = limiter(None, &config().rate_limits, &clock()).unwrap();

    for _ in 0..10 {
        assert_eq!(limiter.admit("a@b.co").await, Ok(Admission::Allowed));
    }
}

#[tokio::test]
async fn with_buckets_an_address_is_limited_to_its_configured_requests() {
    let config = config();
    let allowed = config
        .rate_limits
        .get("password_reset")
        .unwrap()
        .max_requests;
    let store: Arc<dyn TokenBucketStore> = Arc::new(InMemoryBuckets::new());
    let limiter = limiter(Some(&store), &config.rate_limits, &clock()).unwrap();

    for _ in 0..allowed {
        assert_eq!(limiter.admit("a@b.co").await, Ok(Admission::Allowed));
    }

    assert_eq!(limiter.admit("a@b.co").await, Ok(Admission::Limited));
    assert_eq!(limiter.admit("other@b.co").await, Ok(Admission::Allowed));
}

#[test]
fn a_configuration_without_the_limit_is_refused() {
    let store: Arc<dyn TokenBucketStore> = Arc::new(InMemoryBuckets::new());

    let error = limiter(Some(&store), &RateLimitsSettings(Vec::new()), &clock())
        .map(|_limiter| ())
        .unwrap_err();

    assert_eq!(error, MissingLimit("password_reset"));
}
