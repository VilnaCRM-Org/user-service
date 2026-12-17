use std::time::{Duration, SystemTime};

use super::AuthCookie;

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .unwrap()
}

const COOKIE: AuthCookie = AuthCookie {
    standard_max_age: Duration::from_mins(15),
    remember_me_max_age: Duration::from_hours(720),
};

#[test]
fn the_cookie_is_host_prefixed_secure_and_short_lived_by_default() {
    let header = COOKIE.header("a.b.c", false, at(1_000)).unwrap();

    assert_eq!(
        header,
        "__Host-auth_token=a.b.c; expires=Thu, 01 Jan 1970 00:31:40 GMT; Max-Age=900; path=/; secure; httponly; samesite=lax"
    );
}

#[test]
fn remember_me_makes_the_cookie_last_thirty_days() {
    let header = COOKIE.header("a.b.c", true, at(1_000)).unwrap();

    assert!(
        header
            .to_str()
            .unwrap()
            .ends_with("Max-Age=2592000; path=/; secure; httponly; samesite=lax")
    );
}

#[test]
fn a_token_that_is_not_a_header_value_has_no_cookie() {
    assert_eq!(COOKIE.header("line\nbreak", false, at(1_000)), None);
}

#[test]
fn a_time_beyond_the_calendar_has_no_cookie() {
    let end = SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(u64::MAX / 2))
        .unwrap_or(SystemTime::UNIX_EPOCH);

    assert_eq!(COOKIE.header("a.b.c", false, end), None);
}
