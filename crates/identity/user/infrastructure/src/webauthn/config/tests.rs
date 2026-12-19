use std::time::Duration;

use rstest::rstest;

use super::{ConfigurationError, PasskeyConfiguration, PasskeySettings, is_host_name};

const FIVE_MINUTES: Duration = Duration::from_secs(300);

fn origins(list: &[&str]) -> Vec<String> {
    list.iter().map(|origin| (*origin).to_owned()).collect()
}

fn settings<'a>(rp_id: &'a str, allowed: &'a [String], production: bool) -> PasskeySettings<'a> {
    PasskeySettings {
        rp_id,
        rp_name: "VilnaCRM User Service",
        allowed_origins: allowed,
        timeout: FIVE_MINUTES,
        challenge_ttl: FIVE_MINUTES,
        production,
    }
}

fn failure(settings: &PasskeySettings<'_>) -> String {
    PasskeyConfiguration::create(settings)
        .unwrap_err()
        .to_string()
}

fn development(allowed: &[&str]) -> Result<PasskeyConfiguration, ConfigurationError> {
    PasskeyConfiguration::create(&settings("localhost", &origins(allowed), false))
}

#[test]
fn the_settings_of_the_development_environment_are_accepted_and_normalised() {
    let allowed = origins(&[
        "http://localhost",
        "https://LocalHost",
        "http://localhost:8080",
    ]);
    let configuration = PasskeyConfiguration::create(&PasskeySettings {
        rp_id: "  LocalHost ",
        rp_name: "  VilnaCRM User Service ",
        ..settings("localhost", &allowed, false)
    })
    .unwrap();

    assert_eq!(configuration.rp_id(), "localhost");
    assert_eq!(configuration.rp_name(), "VilnaCRM User Service");
    assert_eq!(configuration.timeout(), FIVE_MINUTES);
    assert_eq!(configuration.challenge_ttl(), FIVE_MINUTES);
    let urls: Vec<&str> = configuration
        .allowed_origins()
        .iter()
        .map(url::Url::as_str)
        .collect();
    assert_eq!(
        urls,
        [
            "http://localhost/",
            "https://localhost/",
            "http://localhost:8080/"
        ]
    );
}

#[test]
fn a_production_configuration_needs_https_origins_of_the_relying_party() {
    let allowed = origins(&["https://example.com", "https://app.example.com:8443"]);

    let configuration =
        PasskeyConfiguration::create(&settings("example.com", &allowed, true)).unwrap();

    assert_eq!(configuration.rp_id(), "example.com");
    assert_eq!(configuration.allowed_origins().len(), 2);
}

#[rstest]
#[case("", "Passkey relying party ID must be configured.")]
#[case("   ", "Passkey relying party ID must be configured.")]
#[case(".example.com", "Passkey relying party ID must be a host name.")]
#[case("example.com.", "Passkey relying party ID must be a host name.")]
#[case("127.0.0.1", "Passkey relying party ID must be a host name.")]
#[case("::1", "Passkey relying party ID must be a host name.")]
#[case("exa mple.com", "Passkey relying party ID must be a host name.")]
#[case("-example.com", "Passkey relying party ID must be a host name.")]
#[case("exämple.com", "Passkey relying party ID must be a host name.")]
fn a_relying_party_id_that_is_not_a_host_name_is_refused(
    #[case] rp_id: &str,
    #[case] message: &str,
) {
    let allowed = origins(&["http://localhost"]);

    assert_eq!(failure(&settings(rp_id, &allowed, false)), message);
}

#[rstest]
#[case("com")]
#[case("localhost")]
#[case("co.uk")]
#[case("github.io")]
#[case("foo.kobe.jp")]
#[case("EXAMPLE")]
fn a_production_relying_party_id_that_is_a_public_suffix_is_refused(#[case] rp_id: &str) {
    let allowed = origins(&["https://example.com"]);

    assert_eq!(
        failure(&settings(rp_id, &allowed, true)),
        "Production passkey relying party ID must be a public host name."
    );
}

#[rstest]
#[case("example.com")]
#[case("EXAMPLE.com")]
#[case("example.co.uk")]
#[case("user.github.io")]
#[case("city.kobe.jp")]
fn a_production_relying_party_id_below_a_public_suffix_is_accepted(#[case] rp_id: &str) {
    let host = rp_id.to_ascii_lowercase();
    let allowed = origins(&[&format!("https://{host}")]);

    assert!(PasskeyConfiguration::create(&settings(rp_id, &allowed, true)).is_ok());
}

#[test]
fn a_relying_party_id_that_is_a_public_suffix_passes_outside_production() {
    let allowed = origins(&["https://github.io"]);

    assert!(PasskeyConfiguration::create(&settings("github.io", &allowed, false)).is_ok());
}

#[test]
fn a_relying_party_name_is_required() {
    let allowed = origins(&["http://localhost"]);

    let message = failure(&PasskeySettings {
        rp_name: "  ",
        ..settings("localhost", &allowed, false)
    });

    assert_eq!(message, "Passkey relying party name must be configured.");
}

#[rstest]
#[case(
    Duration::ZERO,
    FIVE_MINUTES,
    "Passkey timeout must be greater than zero."
)]
#[case(
    Duration::from_secs(601),
    FIVE_MINUTES,
    "Passkey timeout must not exceed 600 seconds."
)]
#[case(
    FIVE_MINUTES,
    Duration::ZERO,
    "Passkey challenge TTL must be greater than zero."
)]
#[case(
    FIVE_MINUTES,
    Duration::from_secs(601),
    "Passkey challenge TTL must not exceed 600 seconds."
)]
fn the_timeout_and_the_challenge_lifetime_are_bounded(
    #[case] timeout: Duration,
    #[case] challenge_ttl: Duration,
    #[case] message: &str,
) {
    let allowed = origins(&["http://localhost"]);

    let found = failure(&PasskeySettings {
        timeout,
        challenge_ttl,
        ..settings("localhost", &allowed, false)
    });

    assert_eq!(found, message);
}

#[test]
fn ten_minutes_are_the_longest_timeout_and_lifetime() {
    let allowed = origins(&["http://localhost"]);

    let configuration = PasskeyConfiguration::create(&PasskeySettings {
        timeout: Duration::from_mins(10),
        challenge_ttl: Duration::from_mins(10),
        ..settings("localhost", &allowed, false)
    })
    .unwrap();

    assert_eq!(configuration.timeout(), Duration::from_mins(10));
    assert_eq!(configuration.challenge_ttl(), Duration::from_mins(10));
}

#[test]
fn at_least_one_origin_is_required() {
    for allowed in [&[][..], &["", "  "][..]] {
        let message = failure(&settings("localhost", &origins(allowed), false));

        assert_eq!(
            message,
            "At least one passkey allowed origin must be configured."
        );
    }
}

#[rstest]
#[case(
    "https://*.example.com",
    "Passkey allowed origins cannot contain wildcards."
)]
#[case("example.com", "Passkey allowed origin must be a browser origin.")]
#[case(
    "ftp://example.com",
    "Passkey allowed origin must be a browser origin."
)]
#[case(
    "https://example.com/",
    "Passkey allowed origin must be a browser origin."
)]
#[case(
    "https://example.com/path",
    "Passkey allowed origin must be a browser origin."
)]
#[case(
    "https://example.com?x=1",
    "Passkey allowed origin must be a browser origin."
)]
#[case(
    "https://example.com#x",
    "Passkey allowed origin must be a browser origin."
)]
#[case(
    "https://user@example.com",
    "Passkey allowed origin must be a browser origin."
)]
#[case(
    "https://example.com:abc",
    "Passkey allowed origin must be a browser origin."
)]
#[case(
    "https://example.com:99999",
    "Passkey allowed origin must be a browser origin."
)]
#[case(
    "https://.example.com",
    "Passkey allowed origin must be a browser origin."
)]
#[case(
    "https://example..com",
    "Passkey allowed origin must be a browser origin."
)]
#[case("https://[::1", "Passkey allowed origin must be a browser origin.")]
#[case("https://[::1]x", "Passkey allowed origin must be a browser origin.")]
#[case("https://", "Passkey allowed origin must be a browser origin.")]
#[case(
    "https://1.2.3.4.5",
    "Passkey allowed origin must be a browser origin."
)]
#[case(
    "http://example.com",
    "HTTP passkey allowed origins are only allowed for localhost."
)]
fn an_origin_that_is_not_a_browser_origin_is_refused(#[case] origin: &str, #[case] message: &str) {
    assert_eq!(development(&[origin]).unwrap_err().to_string(), message);
}

#[test]
fn an_origin_keeps_its_explicit_port_and_lowercases_its_host() {
    let configuration = development(&[
        "HTTPS://Example.COM:443",
        "http://127.0.0.1:8000",
        "http://[::1]:3000",
        "https://example.com:",
        "http://[::1]",
    ])
    .unwrap();

    let origins: Vec<String> = configuration
        .allowed_origins()
        .iter()
        .map(|url| url.origin().ascii_serialization())
        .collect();
    assert_eq!(
        origins,
        [
            "https://example.com",
            "http://127.0.0.1:8000",
            "http://[::1]:3000",
            "https://example.com",
            "http://[::1]"
        ]
    );
}

#[rstest]
#[case(
    "http://localhost",
    "Production passkey allowed origins must use HTTPS."
)]
#[case(
    "https://other.org",
    "Production passkey allowed origin host must match the relying party ID or subdomain."
)]
#[case(
    "https://notexample.com",
    "Production passkey allowed origin host must match the relying party ID or subdomain."
)]
fn a_production_origin_must_be_https_and_belong_to_the_relying_party(
    #[case] origin: &str,
    #[case] message: &str,
) {
    let allowed = origins(&[origin]);

    assert_eq!(failure(&settings("example.com", &allowed, true)), message);
}

#[rstest]
#[case("example.com", true)]
#[case("localhost", true)]
#[case("a-b.example.com", true)]
#[case("1.2.3", true)]
#[case("", false)]
#[case("a..b", false)]
#[case("a_b.com", false)]
#[case("-a.com", false)]
#[case("a-.com", false)]
fn host_names_follow_the_php_hostname_filter(#[case] host: &str, #[case] valid: bool) {
    assert_eq!(is_host_name(host), valid);
}

#[test]
fn a_host_name_label_has_at_most_63_characters_and_a_name_253() {
    assert!(is_host_name(&"a".repeat(63)));
    assert!(!is_host_name(&"a".repeat(64)));
    assert!(is_host_name(&format!(
        "{0}.{0}.{0}.{1}",
        "a".repeat(63),
        "a".repeat(61)
    )));
    assert!(!is_host_name(&format!(
        "{0}.{0}.{0}.{1}",
        "a".repeat(63),
        "a".repeat(62)
    )));
}

#[test]
fn an_ipv6_address_that_is_not_loopback_is_a_browser_origin() {
    let configuration = development(&["https://[2001:db8::1]:8443"]).unwrap();

    let origins: Vec<String> = configuration
        .allowed_origins()
        .iter()
        .map(|url| url.origin().ascii_serialization())
        .collect();
    assert_eq!(origins, ["https://[2001:db8::1]:8443"]);
}
