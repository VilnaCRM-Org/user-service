use std::sync::Arc;
use std::time::Duration;

use shared_domain::breaker::OPEN_DURATION;
use shared_domain::port::kv::{FailureLimits, KeyValueStore as _};

use super::super::doubles::{Mode, Pair, Switch};
use super::GuardedCache;

const TTL: Duration = Duration::from_mins(10);
const LIMITS: FailureLimits = FailureLimits {
    window: TTL,
    max_attempts: 1,
    lock_ttl: TTL,
};

fn cache(pair: &Pair) -> GuardedCache {
    GuardedCache::new(
        Arc::<Switch>::clone(&pair.valkey),
        Arc::clone(&pair.guard),
        TTL,
    )
}

#[tokio::test(start_paused = true)]
async fn it_is_the_store_while_valkey_answers() {
    let pair = Pair::new();
    let cache = cache(&pair);

    cache.set("a", "1", TTL).await.unwrap();
    assert!(!cache.set_if_absent("a", "2", TTL).await.unwrap());
    assert_eq!(cache.get("a").await.unwrap().as_deref(), Some("1"));
    assert_eq!(cache.expires_in("a").await.unwrap(), Some(TTL));
    assert!(cache.set_if_absent("b", "3", TTL).await.unwrap());
    assert_eq!(cache.get("b").await.unwrap().as_deref(), Some("3"));
    assert_eq!(
        cache.get_and_delete("a").await.unwrap().as_deref(),
        Some("1")
    );
    assert!(!cache.delete("a").await.unwrap());
    assert_eq!(cache.delete_many(&["a".to_owned()]).await.unwrap(), 0);
    assert_eq!(
        cache.increment_with_window("n", TTL).await.unwrap().count,
        1
    );
    assert!(cache.count_failure("c", "l", LIMITS).await.unwrap());
}

#[tokio::test(start_paused = true)]
async fn an_open_breaker_makes_every_read_a_miss_and_asks_nobody() {
    let pair = Pair::new();
    let cache = cache(&pair);
    pair.open().await;

    assert_eq!(cache.get("a").await.unwrap(), None);
    cache.set("a", "1", TTL).await.unwrap();
    assert!(!cache.set_if_absent("a", "1", TTL).await.unwrap());
    assert_eq!(cache.delete_many(&["a".to_owned()]).await.unwrap(), 0);
    assert!(cache.increment_with_window("n", TTL).await.is_err());
    assert!(cache.count_failure("c", "l", LIMITS).await.is_err());

    assert_eq!(pair.valkey.calls(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_failure_of_valkey_itself_is_reported() {
    let pair = Pair::new();
    pair.valkey.turn(Mode::Down);

    assert!(cache(&pair).get("a").await.is_err());
}

#[tokio::test(start_paused = true)]
async fn an_entry_that_could_not_be_forgotten_is_not_read_when_valkey_is_back() {
    let pair = Pair::new();
    let cache = cache(&pair);
    cache.set("user", "old", TTL).await.unwrap();
    pair.open().await;
    cache.delete("user").await.unwrap();
    tokio::time::advance(OPEN_DURATION).await;
    cache.set("other", "new", TTL).await.unwrap();

    assert_eq!(cache.get("user").await.unwrap(), None, "it is still there");
    assert_eq!(cache.get("other").await.unwrap(), None);

    // Every entry from before the removal is gone one lifetime after it: reads start again just then.
    let last = Duration::from_millis(1);
    tokio::time::advance(TTL.saturating_sub(OPEN_DURATION).saturating_sub(last)).await;
    assert_eq!(cache.get("other").await.unwrap(), None);
    tokio::time::advance(last).await;
    assert_eq!(cache.get("other").await.unwrap().as_deref(), Some("new"));
}
