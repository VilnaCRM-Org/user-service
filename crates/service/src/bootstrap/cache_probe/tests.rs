use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use health_check_domain::{Dependency, HealthProbe as _};
use health_check_infrastructure::ValkeyProbe;
use shared_domain::port::kv::KeyValueStore;
use shared_domain::{Clock, NoMetrics};
use shared_infrastructure::fallback::{GuardedCache, ValkeyGuard};
use test_support::clock::FakeClock;
use test_support::kv::FakeKeyValueStore;

use super::CacheProbe;

fn guard() -> Arc<ValkeyGuard> {
    let limit = Duration::from_millis(100);
    Arc::new(ValkeyGuard::new(limit, limit, Arc::new(NoMetrics)))
}

fn clock() -> Arc<dyn Clock> {
    Arc::new(FakeClock::at(UNIX_EPOCH))
}

fn working() -> Arc<dyn KeyValueStore> {
    Arc::new(FakeKeyValueStore::new(clock()))
}

fn lost() -> Arc<dyn KeyValueStore> {
    Arc::new(FakeKeyValueStore::failing(clock()))
}

fn probe(valkey: Arc<dyn KeyValueStore>, standby: Arc<dyn KeyValueStore>) -> CacheProbe {
    CacheProbe::new(ValkeyProbe::new(valkey), guard(), standby)
}

#[tokio::test]
async fn it_passes_while_one_of_the_two_stores_answers() {
    probe(working(), lost()).check().await.unwrap();
    probe(lost(), working()).check().await.unwrap();
}

#[tokio::test]
async fn it_fails_when_neither_answers() {
    let probe = probe(lost(), lost());

    probe.check().await.unwrap_err();
    assert_eq!(probe.dependency(), Dependency::Cache);
}

#[tokio::test]
async fn it_passes_without_asking_valkey_while_the_breaker_is_open() {
    let probe = probe(lost(), working());

    for _ in 0..7 {
        probe.check().await.unwrap();
    }
}

/// A cache behind an open breaker takes every write and holds nothing, as a broken Valkey would.
#[tokio::test]
async fn a_valkey_that_forgets_what_it_is_given_is_reported() {
    let open = guard();
    for _ in 0..5 {
        open.call(lost().get("a")).await.unwrap_err();
    }
    let forgetful = GuardedCache::new(working(), open, Duration::from_secs(1));

    let error = probe(Arc::new(forgetful), working())
        .check()
        .await
        .unwrap_err();

    assert_eq!(
        error.to_string(),
        "Valkey did not return the value that was stored"
    );
}
