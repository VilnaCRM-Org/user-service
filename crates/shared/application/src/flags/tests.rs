use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use shared_domain::port::flags::FlagEvaluator;
use test_support::flags::FakeFlags;

use super::{Flag, K8S_EXPOSURE, LOCAL_SMOKE, RequestFlags};

/// Counts how often the relay is asked.
#[derive(Debug, Default)]
struct CountingRelay {
    asked: AtomicU32,
}

#[async_trait::async_trait]
impl FlagEvaluator for CountingRelay {
    async fn evaluate(&self, _key: &str, _default: bool) -> bool {
        self.asked.fetch_add(1, Ordering::SeqCst);
        true
    }
}

#[test]
fn every_flag_key_is_a_constant_that_is_off_by_default() {
    assert_eq!(K8S_EXPOSURE.key, "user-service.k8s-exposure");
    assert_eq!(LOCAL_SMOKE.key, "local-smoke");
    assert_eq!([K8S_EXPOSURE.default, LOCAL_SMOKE.default], [false, false]);
    assert_eq!(
        Flag::off("x"),
        Flag {
            key: "x",
            default: false
        }
    );
}

#[tokio::test]
async fn the_value_of_the_relay_is_returned() {
    let relay = FakeFlags::new();
    relay.set(K8S_EXPOSURE.key, true);
    let flags = RequestFlags::new(Arc::new(relay));

    assert!(flags.is_on(K8S_EXPOSURE).await);
    assert!(!flags.is_on(LOCAL_SMOKE).await);
}

#[tokio::test]
async fn a_relay_that_is_down_gives_the_default() {
    let flags = RequestFlags::new(Arc::new(FakeFlags::failing()));

    assert!(!flags.is_on(K8S_EXPOSURE).await);
    assert!(
        flags
            .is_on(Flag {
                key: "on",
                default: true
            })
            .await
    );
}

#[tokio::test]
async fn a_flag_is_asked_once_per_request() {
    let relay = Arc::new(CountingRelay::default());
    let flags = RequestFlags::new(Arc::<CountingRelay>::clone(&relay));

    assert!(flags.is_on(K8S_EXPOSURE).await);
    assert!(flags.is_on(K8S_EXPOSURE).await);
    assert!(flags.is_on(LOCAL_SMOKE).await);

    assert_eq!(relay.asked.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn the_memo_survives_a_poisoned_lock() {
    let flags = Arc::new(RequestFlags::new(Arc::new(FakeFlags::new())));
    let poisoner = Arc::clone(&flags);
    let joined = std::thread::spawn(move || {
        let _guard = poisoner.memo.lock().unwrap();
        panic!("poison");
    })
    .join();
    assert!(joined.is_err());

    assert!(!flags.is_on(K8S_EXPOSURE).await);
}
