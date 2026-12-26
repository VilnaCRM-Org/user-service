use std::net::IpAddr;
use std::time::Duration;

use rstest::rstest;
use test_support::keys::AUTHORITY_PEM;

use super::{
    Cidr, Collector, Secret, cidrs, commit_sha, flag, header_name, holds_certificates, hours,
    http_url, humantime, int, interval, iso_duration, list, millis, non_empty, one_of,
    optional_http_url, origin, origins, path, seconds, secret, text, valkey_url,
};
use crate::config::catalogue::Raw;

struct Args(Option<&'static str>);

impl Raw for Args {
    fn raw(&self, _name: &str) -> Option<&str> {
        self.0
    }
}

#[test]
fn a_set_variable_is_read_as_it_is() {
    let mut collector = Collector::default();

    let value = collector.read(&Args(Some("custom")), "JWT_ISSUER", non_empty);

    assert_eq!(value.as_deref(), Some("custom"));
    assert_eq!(collector.problems.len(), 0);
}

#[rstest]
#[case::unset(None)]
#[case::empty(Some(""))]
#[case::blank(Some("  "))]
fn an_unset_or_blank_variable_takes_its_default(#[case] raw: Option<&'static str>) {
    let mut collector = Collector::default();

    let value = collector.read(&Args(raw), "JWT_ISSUER", non_empty);

    assert_eq!(value.as_deref(), Some("vilnacrm-user-service"));
}

#[test]
fn a_variable_outside_the_catalogue_is_required() {
    let mut collector = Collector::default();

    let value = collector.read(&Args(None), "NOT_A_VARIABLE", text);

    assert_eq!(value, None);
    assert_eq!(collector.problems.len(), 1);
    assert_eq!(collector.problems[0].variable, "NOT_A_VARIABLE");
    assert_eq!(collector.problems[0].reason, "is required");
}

#[test]
fn a_parse_failure_is_recorded_under_the_variable_and_never_echoes_the_value() {
    let mut collector = Collector::default();

    let value = collector.read(&Args(Some("hunter2")), "APP_SECRET", flag);

    assert_eq!(value, None);
    assert_eq!(collector.problems.len(), 1);
    assert!(!collector.problems[0].reason.contains("hunter2"));
}

#[test]
fn a_rule_between_variables_records_its_reason() {
    let mut collector = Collector::default();

    collector.reject("APP_SECRET", String::from("must differ"));
    collector.reject("APP_SECRET", "must be long");

    let reasons: Vec<_> = collector
        .problems
        .iter()
        .map(|p| p.reason.as_str())
        .collect();
    assert_eq!(reasons, ["must differ", "must be long"]);
}

#[test]
fn a_secret_hides_its_value_from_debug_and_exposes_it_on_request() {
    let secret = Secret::new("hunter2");

    assert_eq!(format!("{secret:?}"), "Secret(<redacted>)");
    assert_eq!(secret.expose(), "hunter2");
    assert!(!secret.is_empty());
    assert!(Secret::new("").is_empty());
}

#[test]
fn text_and_secret_accept_anything() {
    assert_eq!(text(""), Ok(String::new()));
    assert_eq!(text("a b"), Ok("a b".to_owned()));
    assert_eq!(secret("x").unwrap().expose(), "x");
}

#[test]
fn non_empty_rejects_blank_text() {
    assert_eq!(non_empty("a"), Ok("a".to_owned()));
    assert_eq!(non_empty(" "), Err("must not be empty".to_owned()));
}

#[rstest]
#[case("true", true)]
#[case("1", true)]
#[case("false", false)]
#[case("0", false)]
fn a_flag_is_true_false_one_or_zero(#[case] raw: &str, #[case] expected: bool) {
    assert_eq!(flag(raw), Ok(expected));
}

#[test]
fn a_flag_rejects_other_words() {
    assert_eq!(flag("yes"), Err("must be true, false, 1 or 0".to_owned()));
}

#[rstest]
#[case("1", Some(1))]
#[case("100", Some(100))]
#[case("0", None)]
#[case("101", None)]
#[case("-1", None)]
#[case("ten", None)]
fn an_integer_stays_inside_its_bounds(#[case] raw: &str, #[case] expected: Option<u32>) {
    let parsed = int(1_u32..=100)(raw);

    assert_eq!(parsed.ok(), expected);
}

#[test]
fn an_integer_error_states_the_bounds() {
    assert_eq!(
        int(1_u32..=100)("0"),
        Err("must be an integer from 1 to 100".to_owned())
    );
}

#[test]
fn seconds_millis_and_hours_convert_to_durations() {
    assert_eq!(seconds(1..=10)("3"), Ok(Duration::from_secs(3)));
    assert_eq!(millis(1..=10_000)("1500"), Ok(Duration::from_millis(1500)));
    assert_eq!(hours(1..=10)("2"), Ok(Duration::from_secs(7200)));
    assert!(seconds(1..=10)("11").is_err());
    assert!(hours(1..=10)("0").is_err());
}

#[test]
fn humantime_reads_the_documented_syntax() {
    assert_eq!(humantime("500ms"), Ok(Duration::from_millis(500)));
    assert_eq!(
        humantime("soon"),
        Err("must be a duration such as 500ms, 2s or 1m".to_owned())
    );
}

#[rstest]
#[case("PT1H", 3_600)]
#[case("PT10M", 600)]
#[case("PT30S", 30)]
#[case("P1M", 2_592_000)]
#[case("P1D", 86_400)]
#[case("P2W", 1_209_600)]
#[case("P1Y", 31_536_000)]
#[case("P1DT12H", 129_600)]
#[case("PT1H30M", 5_400)]
fn an_iso_duration_is_converted_to_seconds(#[case] raw: &str, #[case] seconds: u64) {
    assert_eq!(iso_duration(raw), Ok(Duration::from_secs(seconds)));
}

#[rstest]
#[case::no_prefix("1H")]
#[case::empty("P")]
#[case::empty_time("PT")]
#[case::zero("PT0S")]
#[case::unknown_unit("P1X")]
#[case::out_of_order("PT1M1H")]
#[case::not_a_number("PTxH")]
#[case::overflow("P18446744073709551615Y")]
#[case::sum_overflow("P584942417355Y584942417355Y")]
fn a_malformed_iso_duration_is_rejected(#[case] raw: &str) {
    assert_eq!(
        iso_duration(raw),
        Err("must be an ISO 8601 duration such as PT1H or P1M".to_owned())
    );
}

#[rstest]
#[case("1 minute", 60)]
#[case("5 minutes", 300)]
#[case("1 hour", 3_600)]
#[case("2 hours", 7_200)]
#[case("1 day", 86_400)]
#[case("30 seconds", 30)]
#[case("1 second", 1)]
fn an_interval_is_converted_to_seconds(#[case] raw: &str, #[case] seconds: u64) {
    assert_eq!(interval(raw), Ok(Duration::from_secs(seconds)));
}

#[rstest]
#[case::no_unit("5")]
#[case::unknown_unit("1 fortnight")]
#[case::not_a_number("x minutes")]
#[case::zero("0 minutes")]
#[case::overflow("18446744073709551615 days")]
fn a_malformed_interval_is_rejected(#[case] raw: &str) {
    assert_eq!(
        interval(raw),
        Err("must be an interval such as \"1 minute\" or \"2 hours\"".to_owned())
    );
}

#[rstest]
#[case("http://localhost", true)]
#[case("https://example.com:8443/path", true)]
#[case("https://user:pw@example.com", true)]
#[case("ftp://example.com", false)]
#[case("example.com", false)]
#[case("http://", false)]
#[case("http://host:99999", false)]
#[case("http://host:-1", false)]
fn an_http_url_has_a_scheme_a_host_and_a_valid_port(#[case] raw: &str, #[case] valid: bool) {
    assert_eq!(http_url(raw).is_ok(), valid);
}

#[rstest]
#[case("redis://valkey:6379/0", true)]
#[case("rediss://valkey:6380", true)]
#[case("http://valkey", false)]
#[case("redis://", false)]
#[case("valkey", false)]
#[case("rediss+sentinel://user:pw@a:26379,b/valkey", true)]
#[case("redis+sentinel://a/valkey", true)]
#[case("rediss+sentinel://a:26379", false)]
#[case("rediss+sentinel:///valkey", false)]
#[case("http+sentinel://a/valkey", false)]
fn a_valkey_url_uses_the_redis_scheme(#[case] raw: &str, #[case] valid: bool) {
    assert_eq!(valkey_url(raw).is_ok(), valid);
}

#[test]
fn an_optional_url_may_be_empty() {
    assert_eq!(optional_http_url(""), Ok(None));
    assert_eq!(
        optional_http_url("http://a.test"),
        Ok(Some("http://a.test".to_owned()))
    );
    assert!(optional_http_url("a.test").is_err());
}

#[rstest]
#[case("/settings", true)]
#[case("/", true)]
#[case("settings", false)]
#[case("/a?b", false)]
#[case("/a#b", false)]
#[case("/a b", false)]
fn a_path_is_absolute(#[case] raw: &str, #[case] valid: bool) {
    assert_eq!(path(raw).is_ok(), valid);
}

#[rstest]
#[case("https://example.com", true)]
#[case("http://localhost:8080", true)]
#[case("https://example.com/", false)]
#[case("https://example.com/app", false)]
#[case("https://example.com?x=1", false)]
#[case("https://example.com#x", false)]
#[case("ftp://example.com", false)]
#[case("example.com", false)]
fn an_origin_has_no_path(#[case] raw: &str, #[case] valid: bool) {
    assert_eq!(origin(raw).is_ok(), valid);
}

#[test]
fn origins_are_a_comma_separated_list() {
    assert_eq!(
        origins("https://a.test, http://b.test:81 ,"),
        Ok(vec![
            "https://a.test".to_owned(),
            "http://b.test:81".to_owned()
        ])
    );
    assert!(origins("https://a.test,nope").is_err());
}

#[test]
fn a_list_drops_blank_items() {
    assert_eq!(list(" a, ,b ,"), ["a", "b"]);
    assert_eq!(list(""), Vec::<String>::new());
}

#[test]
fn cidrs_hold_an_address_and_a_prefix() {
    assert_eq!(
        cidrs("127.0.0.1/32, 10.0.0.0/8,::1/128"),
        Ok(vec![
            Cidr {
                address: "127.0.0.1".parse::<IpAddr>().unwrap(),
                prefix: 32
            },
            Cidr {
                address: "10.0.0.0".parse::<IpAddr>().unwrap(),
                prefix: 8
            },
            Cidr {
                address: "::1".parse::<IpAddr>().unwrap(),
                prefix: 128
            },
        ])
    );
}

#[rstest]
#[case::no_prefix("10.0.0.1")]
#[case::bad_address("nope/8")]
#[case::prefix_too_long_v4("10.0.0.0/33")]
#[case::prefix_too_long_v6("::1/129")]
#[case::bad_prefix("10.0.0.0/x")]
fn a_malformed_cidr_is_rejected(#[case] raw: &str) {
    assert_eq!(
        cidrs(raw),
        Err("must be a comma-separated list of CIDR networks such as 10.0.0.0/8".to_owned())
    );
}

#[test]
fn a_header_name_is_normalised_to_lower_case() {
    assert_eq!(
        header_name("X-Forwarded-For"),
        Ok("x-forwarded-for".to_owned())
    );
    assert_eq!(
        header_name("not a header"),
        Err("must be an HTTP header name".to_owned())
    );
}

#[test]
fn one_of_accepts_only_the_listed_words() {
    let parse = one_of(&["a", "b"]);

    assert_eq!(parse("a"), Ok("a".to_owned()));
    assert_eq!(
        one_of(&["a", "b"])("c"),
        Err("must be one of a, b".to_owned())
    );
}

#[rstest]
#[case("", true)]
#[case("0123456789abcdef0123456789abcdef01234567", true)]
#[case("0123456789ABCDEF0123456789abcdef01234567", false)]
#[case("0123456789abcdef0123456789abcdef0123456", false)]
#[case("0123456789abcdef0123456789abcdef0123456g", false)]
fn a_commit_is_a_full_sha(#[case] raw: &str, #[case] valid: bool) {
    assert_eq!(commit_sha(raw).is_ok(), valid);
}

#[test]
fn a_refused_sentinel_url_does_not_print_its_password() {
    let reason = valkey_url("rediss+sentinel://user:hunter2@a:26379").unwrap_err();

    assert!(!reason.contains("hunter2"), "{reason}");
}

#[rstest]
#[case::one(AUTHORITY_PEM.to_owned(), true)]
#[case::a_bundle(AUTHORITY_PEM.repeat(2), true)]
#[case::none(String::new(), false)]
#[case::cut_off(first_lines(AUTHORITY_PEM, 4), false)]
#[case::a_line_is_missing(without_a_line(AUTHORITY_PEM), false)]
#[case::the_second_is_cut_off(format!("{AUTHORITY_PEM}{}", first_lines(AUTHORITY_PEM, 2)), false)]
#[case::no_base64("-----BEGIN CERTIFICATE-----\n?\n-----END CERTIFICATE-----\n".to_owned(), false)]
#[case::no_sequence("-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n".to_owned(), false)]
fn an_authority_file_holds_whole_certificates_only(#[case] pem: String, #[case] valid: bool) {
    assert_eq!(holds_certificates(&pem), valid);
}

fn first_lines(pem: &str, count: usize) -> String {
    pem.lines().take(count).collect::<Vec<_>>().join("\n")
}

fn without_a_line(pem: &str) -> String {
    let lines: Vec<&str> = pem.lines().collect();
    [&lines[..3], &lines[4..]].concat().join("\n")
}
