use std::time::Duration;

use shared_domain::{Classified as _, ErrorClass};

use super::{
    ATTEMPT_WINDOW, LOCK_DURATION, LockoutPolicy, LockoutStoreError, MAX_ACCOUNT_ATTEMPTS,
    MAX_ATTEMPTS, UNKNOWN_NETWORK, client_network,
};

#[test]
fn the_default_policy_is_the_php_rule() {
    let policy = LockoutPolicy::default();
    assert_eq!(policy.max_attempts, 20);
    assert_eq!(policy.attempt_window, Duration::from_secs(3_600));
    assert_eq!(policy.lock_duration, Duration::from_mins(15));
    assert_eq!(policy.account_max_attempts, 100);
    assert_eq!(MAX_ACCOUNT_ATTEMPTS, policy.account_max_attempts);
    assert_eq!(MAX_ATTEMPTS, policy.max_attempts);
    assert_eq!(ATTEMPT_WINDOW, policy.attempt_window);
    assert_eq!(LOCK_DURATION, policy.lock_duration);
}

#[test]
fn an_unavailable_store_is_transient_and_names_the_retry_hint() {
    let error = LockoutStoreError {
        retry_after: Duration::from_secs(1),
    };
    assert_eq!(error.class(), ErrorClass::Transient);
    assert_eq!(
        error.to_string(),
        "the lockout store is unavailable; retry after 1s"
    );
}

#[test]
fn an_ipv4_address_belongs_to_its_slash_24() {
    assert_eq!(client_network("203.0.113.77"), "203.0.113.0/24");
    assert_eq!(
        client_network("203.0.113.1"),
        client_network("203.0.113.254")
    );
    assert_ne!(client_network("203.0.113.1"), client_network("203.0.114.1"));
}

#[test]
fn an_ipv6_address_belongs_to_its_slash_64() {
    assert_eq!(
        client_network("2001:db8:1:2:aaaa:bbbb:cccc:dddd"),
        "2001:db8:1:2::/64"
    );
    assert_eq!(
        client_network("2001:db8:1:2::1"),
        client_network("2001:db8:1:2:ffff::9")
    );
    assert_ne!(
        client_network("2001:db8:1:2::1"),
        client_network("2001:db8:1:3::1")
    );
}

#[test]
fn an_ipv4_address_in_the_ipv6_form_is_the_ipv4_network() {
    assert_eq!(client_network("::ffff:203.0.113.9"), "203.0.113.0/24");
}

#[test]
fn a_text_that_is_no_ip_address_shares_one_network() {
    assert_eq!(client_network("not an address"), UNKNOWN_NETWORK);
    assert_eq!(client_network(""), UNKNOWN_NETWORK);
    assert_eq!(client_network(" 203.0.113.9 "), "203.0.113.0/24");
}
