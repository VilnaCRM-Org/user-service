use rstest::rstest;

use super::*;

fn registered(uris: &[&str]) -> Vec<RedirectUri> {
    uris.iter()
        .map(|uri| RedirectUri::parse(uri).unwrap())
        .collect()
}

#[rstest]
#[case::exact("https://example.com", true)]
#[case::another_path("https://example.com/cb", false)]
#[case::another_host("https://evil.example.com", false)]
#[case::a_different_case("https://EXAMPLE.com", false)]
#[case::a_prefix("https://example.com?x=1", false)]
fn a_remote_uri_must_match_exactly(#[case] requested: &str, #[case] expected: bool) {
    assert_eq!(
        is_registered(requested, &registered(&["https://example.com"])),
        expected
    );
}

#[rstest]
#[case::the_same_port("http://127.0.0.1:8080/cb", true)]
#[case::another_port("http://127.0.0.1:9999/cb", true)]
#[case::no_port("http://127.0.0.1/cb", true)]
#[case::another_path("http://127.0.0.1:9999/other", false)]
#[case::another_host("http://127.0.0.2:8080/cb", false)]
#[case::another_scheme("https://127.0.0.1:8080/cb", false)]
fn a_loopback_uri_may_change_its_port(#[case] requested: &str, #[case] expected: bool) {
    assert_eq!(
        is_registered(requested, &registered(&["http://127.0.0.1:8080/cb"])),
        expected
    );
}

#[test]
fn an_ipv6_loopback_uri_may_change_its_port() {
    let known = registered(&["http://[::1]:3000/cb", "not-a-uri"]);

    assert!(is_registered("http://[::1]:4000/cb", &known));
    assert!(!is_registered("http://[::2]:4000/cb", &known));
    assert!(!is_registered("http://[::1:4000/cb", &known));
}

#[rstest]
#[case::text_after_the_bracket("http://[::1]evil.com/cb")]
#[case::text_after_the_port("http://127.0.0.1:80evil.com/cb")]
#[case::text_after_the_bracketed_port("http://[::1]:80evil.com/cb")]
#[case::a_port_that_is_not_a_number("http://127.0.0.1:port/cb")]
fn a_malformed_authority_is_no_loopback_uri(#[case] requested: &str) {
    let known = registered(&["http://127.0.0.1:8080/cb", "http://[::1]:3000/cb"]);

    assert!(!is_registered(requested, &known));
}

#[test]
fn an_empty_port_is_still_a_loopback_uri() {
    let known = registered(&["http://127.0.0.1:8080/cb"]);

    assert!(is_registered("http://127.0.0.1:/cb", &known));
}

#[test]
fn the_userinfo_is_part_of_the_comparison() {
    let known = registered(&["http://user@127.0.0.1:3000/cb"]);

    assert!(is_registered("http://user@127.0.0.1:4000/cb", &known));
    assert!(!is_registered("http://127.0.0.1:4000/cb", &known));
}

#[test]
fn a_client_without_uris_matches_nothing() {
    assert!(!is_registered("https://example.com", &[]));
    assert!(!is_registered("http://127.0.0.1:1/cb", &[]));
}

#[rstest]
#[case::a_secure_loopback("https://127.0.0.1:9999/cb", "https://127.0.0.1:8080/cb")]
#[case::an_insecure_remote_host("http://example.com:81/cb", "http://example.com:80/cb")]
fn only_an_insecure_loopback_uri_may_change_its_port(#[case] requested: &str, #[case] known: &str) {
    assert!(!is_registered(requested, &registered(&[known])));
}
