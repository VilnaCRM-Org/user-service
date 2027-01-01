use std::time::Duration;

use super::{FailureLimits, KeyValueError, KeyValueStore, Window};

/// A store in which one lock stands. It can remove it and fails every other operation.
#[derive(Debug)]
struct Locked(&'static str);

fn unavailable<T>() -> Result<T, KeyValueError> {
    Err(KeyValueError::Unavailable {
        retry_after: Duration::from_secs(1),
    })
}

#[async_trait::async_trait]
impl KeyValueStore for Locked {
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
        unavailable()
    }

    async fn expires_in(&self, _key: &str) -> Result<Option<Duration>, KeyValueError> {
        unavailable()
    }

    async fn set(&self, _key: &str, _value: &str, _ttl: Duration) -> Result<(), KeyValueError> {
        unavailable()
    }

    async fn get_and_delete(&self, _key: &str) -> Result<Option<String>, KeyValueError> {
        unavailable()
    }

    async fn count_failure(
        &self,
        _counter: &str,
        _lock: &str,
        _limits: FailureLimits,
    ) -> Result<bool, KeyValueError> {
        unavailable()
    }

    async fn delete(&self, key: &str) -> Result<bool, KeyValueError> {
        Ok(key == self.0)
    }

    async fn delete_many(&self, _keys: &[String]) -> Result<u64, KeyValueError> {
        unavailable()
    }
}

#[test]
fn the_unavailable_error_names_the_retry_hint() {
    let error = KeyValueError::Unavailable {
        retry_after: Duration::from_secs(2),
    };

    assert_eq!(
        error.to_string(),
        "the key-value store is unavailable; retry after 2s"
    );
}

#[test]
fn a_window_is_a_plain_value() {
    let window = Window {
        count: 3,
        expires_in: Duration::from_secs(5),
    };

    assert_eq!(window, window);
    assert_eq!(window.count, 3);
}

#[tokio::test]
async fn a_store_lifts_a_lock_by_removing_it_and_says_whether_it_stood() {
    let store = Locked("lock:a");

    assert_eq!(store.lift("lock:a").await, Ok(true));
    assert_eq!(store.lift("lock:b").await, Ok(false));
}
