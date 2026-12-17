use std::time::Duration;

use super::AuthCookie;

const COOKIE: AuthCookie = AuthCookie {
    standard_max_age: Duration::from_mins(15),
    remember_me_max_age: Duration::from_hours(720),
};

#[test]
fn the_cookie_is_host_prefixed_secure_and_short_lived_by_default() {
    let header = COOKIE.header("a.b.c", false).unwrap();

    assert_eq!(
        header,
        "__Host-auth_token=a.b.c; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=900"
    );
}

#[test]
fn remember_me_makes_the_cookie_last_thirty_days() {
    let header = COOKIE.header("a.b.c", true).unwrap();

    assert!(header.to_str().unwrap().ends_with("Max-Age=2592000"));
}

#[test]
fn a_token_that_is_not_a_header_value_has_no_cookie() {
    assert_eq!(COOKIE.header("line\nbreak", false), None);
}
