use std::sync::Arc;
use std::time::{Duration, SystemTime};

use health_check_domain::{Dependency, HealthProbe as _};
use shared_domain::Clock;
use shared_domain::port::kv::{FailureLimits, KeyValueError, KeyValueStore, Window};
use test_support::clock::FakeClock;
use test_support::kv::FakeKeyValueStore;

use super::ValkeyProbe;

fn clock() -> Arc<dyn Clock> {
    Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH))
}

fn unavailable<T>() -> Result<T, KeyValueError> {
    Err(KeyValueError::Unavailable {
        retry_after: Duration::from_secs(1),
    })
}

/// A store that accepts a write and answers every read with a fixed result; it fails every other
/// operation.
#[derive(Debug)]
struct Reading(Result<Option<&'static str>, ()>);

#[async_trait::async_trait]
impl KeyValueStore for Reading {
    async fn increment_with_window(
        &self,
        _key: &str,
        _window: Duration,
    ) -> Result<Window, KeyValueError> {
        unavailable()
    }

    async fn set_if_absent(
        &self,
        _key: &str,
        _value: &str,
        _ttl: Duration,
    ) -> Result<bool, KeyValueError> {
        unavailable()
    }

    async fn get(&self, _key: &str) -> Result<Option<String>, KeyValueError> {
        match self.0 {
            Ok(value) => Ok(value.map(str::to_owned)),
            Err(()) => unavailable(),
        }
    }

    async fn expires_in(&self, _key: &str) -> Result<Option<Duration>, KeyValueError> {
        unavailable()
    }

    async fn set(&self, _key: &str, _value: &str, _ttl: Duration) -> Result<(), KeyValueError> {
        Ok(())
    }

    async fn count_failure(
        &self,
        _counter: &str,
        _lock: &str,
        _limits: FailureLimits,
    ) -> Result<bool, KeyValueError> {
        unavailable()
    }

    async fn get_and_delete(&self, _key: &str) -> Result<Option<String>, KeyValueError> {
        unavailable()
    }

    async fn delete(&self, _key: &str) -> Result<bool, KeyValueError> {
        unavailable()
    }

    async fn delete_many(&self, _keys: &[String]) -> Result<u64, KeyValueError> {
        unavailable()
    }
}

#[tokio::test]
async fn a_working_store_passes() {
    let probe = ValkeyProbe::new(Arc::new(FakeKeyValueStore::new(clock())));

    probe.check().await.unwrap();
}

#[tokio::test]
async fn the_probe_leaves_ok_under_its_key_for_a_minute() {
    let store = Arc::new(FakeKeyValueStore::new(clock()));
    let probe = ValkeyProbe::new(Arc::<FakeKeyValueStore>::clone(&store));

    probe.check().await.unwrap();

    assert_eq!(
        store.get("health_check").await.unwrap(),
        Some("ok".to_owned())
    );
}

#[tokio::test]
async fn an_unreachable_store_fails() {
    let probe = ValkeyProbe::new(Arc::new(FakeKeyValueStore::failing(clock())));

    let error = probe.check().await.unwrap_err();

    assert!(error.to_string().contains("unavailable"), "{error}");
}

#[tokio::test]
async fn a_store_that_forgets_the_value_fails() {
    let probe = ValkeyProbe::new(Arc::new(Reading(Ok(None))));

    assert_eq!(
        probe.check().await.unwrap_err().to_string(),
        "Valkey did not return the value that was stored"
    );
}

#[tokio::test]
async fn a_store_that_changes_the_value_fails() {
    let probe = ValkeyProbe::new(Arc::new(Reading(Ok(Some("other")))));

    assert_eq!(
        probe.check().await.unwrap_err().to_string(),
        "Valkey returned a different value than the one stored"
    );
}

#[tokio::test]
async fn a_read_error_fails() {
    let probe = ValkeyProbe::new(Arc::new(Reading(Err(()))));

    assert!(probe.check().await.is_err());
}

#[test]
fn the_probe_stands_for_the_cache() {
    let probe = ValkeyProbe::new(Arc::new(FakeKeyValueStore::new(clock())));

    assert_eq!(probe.dependency(), Dependency::Cache);
}
