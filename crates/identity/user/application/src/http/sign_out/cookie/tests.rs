use std::time::{Duration, SystemTime};

use axum::http::StatusCode;
use axum::http::header::SET_COOKIE;

use super::{cleared_header, cleared_response};

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .unwrap()
}

#[test]
fn the_cookie_is_deleted_with_the_attributes_of_the_sign_in_cookie() {
    let header = cleared_header(at(40_000_000)).unwrap();

    assert_eq!(
        header,
        "__Host-auth_token=deleted; expires=Wed, 08 Apr 1970 23:06:39 GMT; Max-Age=0; path=/; secure; httponly; samesite=lax"
    );
}

#[test]
fn a_clock_before_the_year_the_cookie_is_dated_back_is_clamped_to_the_epoch() {
    let header = cleared_header(at(10)).unwrap();

    assert!(
        header
            .to_str()
            .unwrap()
            .contains("expires=Thu, 01 Jan 1970 00:00:00 GMT;")
    );
}

#[test]
fn the_answer_is_an_empty_204_that_carries_the_cookie() {
    let response = cleared_response(at(40_000_000));

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(
        response.headers()[SET_COOKIE]
            .to_str()
            .unwrap()
            .starts_with("__Host-auth_token=deleted;")
    );
}
