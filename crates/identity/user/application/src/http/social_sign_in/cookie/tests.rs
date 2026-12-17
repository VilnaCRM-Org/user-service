use std::time::{Duration, SystemTime};

use super::FlowCookie;

#[test]
fn the_cookie_is_written_as_symfony_writes_it() {
    let cookie = FlowCookie {
        max_age: Duration::from_secs(600),
    };
    let now = SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_hours(482_136))
        .unwrap();

    let header = cookie.header("abc", now).unwrap();

    assert_eq!(
        header,
        "oauth_flow_binding=abc; expires=Wed, 01 Jan 2025 00:10:00 GMT; Max-Age=600; path=/api/auth/social; secure; httponly; samesite=lax"
    );
}

#[test]
fn a_binding_that_is_no_header_value_has_no_cookie() {
    let cookie = FlowCookie {
        max_age: Duration::from_secs(600),
    };

    assert_eq!(cookie.header("a\nb", SystemTime::UNIX_EPOCH), None);
}

#[test]
fn a_lifetime_past_the_end_of_time_has_no_cookie() {
    let cookie = FlowCookie {
        max_age: Duration::MAX,
    };

    assert_eq!(cookie.header("abc", SystemTime::UNIX_EPOCH), None);
}
