use std::time::{Duration, UNIX_EPOCH};

use shared_domain::port::rate_limit::Consumption;

use super::{answer, seconds, storage_key};

#[test]
fn the_script_answer_is_a_token_or_a_wait_in_milliseconds() {
    assert_eq!(answer(1, 0), Consumption::Accepted);
    assert_eq!(
        answer(0, 1500),
        Consumption::Rejected {
            retry_after: Duration::from_millis(1500)
        }
    );
    assert_eq!(
        answer(0, -1),
        Consumption::Rejected {
            retry_after: Duration::ZERO
        }
    );
}

#[test]
fn the_time_is_in_seconds_since_the_epoch() {
    let later = UNIX_EPOCH.checked_add(Duration::from_millis(2500)).unwrap();
    let before = UNIX_EPOCH.checked_sub(Duration::from_secs(1)).unwrap();

    assert!((seconds(later) - 2.5).abs() < 1e-9);
    assert!(seconds(before).abs() < 1e-9);
}

#[test]
fn the_key_in_valkey_is_a_hash_that_names_no_part_of_the_key() {
    let key = storage_key("signin_email:email:ada@example.com");

    assert!(key.starts_with("rl:"));
    assert_eq!(key.len(), 3 + 43);
    assert!(!key.contains("ada"));
    assert_eq!(key, storage_key("signin_email:email:ada@example.com"));
    assert_ne!(key, storage_key("signin_email:email:bob@example.com"));
}
