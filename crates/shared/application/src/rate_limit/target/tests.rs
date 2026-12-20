use super::Target;

#[test]
fn a_key_names_its_kind_and_its_value() {
    assert_eq!(Target::ip("signin_ip", "10.0.0.1").key, "ip:10.0.0.1");
    assert_eq!(Target::user("user_update", "42").key, "user:42");
    assert_eq!(Target::email("signin_email", "a@b.c").key, "email:a@b.c");
    assert_eq!(Target::client("oauth_token", "app").key, "client:app");
    assert_eq!(Target::ip("signin_ip", "10.0.0.1").limiter, "signin_ip");
}

#[test]
fn two_addresses_of_one_ipv6_prefix_share_a_key() {
    let first = Target::ip("signin_ip", "2001:db8:1:2:aaaa::1");
    let second = Target::ip("signin_ip", "2001:db8:1:2:bbbb::ffff");
    let other = Target::ip("signin_ip", "2001:db8:1:3::1");

    assert_eq!(first, second);
    assert_eq!(first.key, "ip:2001:db8:1:2::/64");
    assert_ne!(first, other);
}

#[test]
fn an_ipv4_mapped_address_keys_as_its_ipv4_address() {
    assert_eq!(
        Target::ip("signin_ip", "::ffff:10.0.0.5").key,
        "ip:10.0.0.5"
    );
    assert_eq!(Target::ip("signin_ip", "unknown").key, "ip:unknown");
}

#[test]
fn a_user_path_id_keys_by_its_lower_case_uuid() {
    let upper = Target::user_path("user_update", "0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D");
    let lower = Target::user_path("user_update", "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d");

    assert_eq!(upper, lower);
    assert_eq!(Target::user_path("user_update", "ABC").key, "user:ABC");
}

#[test]
fn a_missing_subject_keys_by_the_address() {
    assert_eq!(
        Target::subject_or_ip("signout", Some("u-1"), "203.0.113.7").key,
        "user:u-1"
    );
    assert_eq!(
        Target::subject_or_ip("signout", None, "203.0.113.7").key,
        "ip:203.0.113.7"
    );
}
