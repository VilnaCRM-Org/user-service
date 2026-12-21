use std::time::Duration;

use super::{KeyValueError, Window};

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
