use std::time::Duration;

use rstest::rstest;
use shared_domain::port::kv::{KeyValueError, KeyValueStore as _, Window};

use super::{InvalidValkeyUrl, ValkeySettings, ValkeyStore, left_of, millis, window_of};

const RETRY_AFTER: Duration = Duration::from_secs(3);

fn settings(url: &str) -> ValkeySettings {
    ValkeySettings {
        url: url.to_owned(),
        connect_timeout: Duration::from_millis(200),
        command_timeout: Duration::from_millis(200),
        retry_after: RETRY_AFTER,
        ca_pem: None,
    }
}

#[rstest]
#[case(Duration::ZERO, 1)]
#[case(Duration::from_micros(10), 1)]
#[case(Duration::from_secs(60), 60_000)]
#[case(Duration::MAX, i64::MAX)]
fn the_expiry_is_whole_milliseconds_and_never_zero(#[case] duration: Duration, #[case] ms: i64) {
    assert_eq!(millis(duration), ms);
}

#[test]
fn the_script_reply_is_the_count_and_the_time_left() {
    assert_eq!(
        window_of((3, 1500)),
        Window {
            count: 3,
            expires_in: Duration::from_millis(1500)
        }
    );
    assert_eq!(
        window_of((-1, -1)),
        Window {
            count: 0,
            expires_in: Duration::ZERO
        }
    );
}

#[test]
fn a_url_that_names_no_server_is_refused() {
    assert_eq!(
        ValkeyStore::new(settings("http://valkey")).unwrap_err(),
        InvalidValkeyUrl::Scheme
    );
}

#[test]
fn the_debug_text_hides_the_credentials() {
    let text = format!("{:?}", settings("redis://app:hunter2@127.0.0.1:1/0"));
    let store = ValkeyStore::new(settings("redis://app:hunter2@127.0.0.1:1/0")).unwrap();

    assert!(!text.contains("hunter2"));
    assert!(!format!("{store:?}").contains("hunter2"));
    assert_eq!(
        text,
        "ValkeySettings { connect_timeout: 200ms, command_timeout: 200ms, retry_after: 3s, .. }"
    );
    let shown = format!("{store:?}");
    assert!(
        shown.starts_with("ValkeyStore { endpoint: Direct("),
        "{shown}"
    );
    assert!(shown.ends_with(", .. }"), "{shown}");
}

#[tokio::test]
async fn every_operation_of_an_unreachable_store_is_unavailable_with_the_retry_hint() {
    let store = ValkeyStore::new(settings("redis://127.0.0.1:1/0")).unwrap();
    let unavailable = KeyValueError::Unavailable {
        retry_after: RETRY_AFTER,
    };
    let ttl = Duration::from_secs(60);

    assert_eq!(store.get("k").await, Err(unavailable));
    assert_eq!(store.expires_in("k").await, Err(unavailable));
    assert_eq!(store.set("k", "v", ttl).await, Err(unavailable));
    assert_eq!(store.set_if_absent("k", "v", ttl).await, Err(unavailable));
    assert_eq!(
        store.increment_with_window("k", ttl).await,
        Err(unavailable)
    );
    assert_eq!(store.get_and_delete("k").await, Err(unavailable));
    assert_eq!(store.delete("k").await, Err(unavailable));
    assert_eq!(
        store.delete_many(&["k".to_owned(), "l".to_owned()]).await,
        Err(unavailable)
    );
}

#[tokio::test]
async fn deleting_no_keys_needs_no_round_trip() {
    let store = ValkeyStore::new(settings("redis://127.0.0.1:1/0")).unwrap();

    assert_eq!(store.delete_many(&[]).await, Ok(0));
}

#[tokio::test]
async fn forgetting_a_generation_that_is_not_cached_changes_nothing() {
    let store = ValkeyStore::new(settings("redis://127.0.0.1:1")).unwrap();

    store.forget(99).await;

    assert!(store.slot.lock().await.connection.is_none());
}

#[test]
fn a_negative_answer_of_pttl_is_no_time_left_to_report() {
    assert_eq!(left_of(1_500), Some(Duration::from_millis(1_500)));
    assert_eq!(left_of(0), Some(Duration::ZERO));
    assert_eq!(left_of(-1), None);
    assert_eq!(left_of(-2), None);
}
