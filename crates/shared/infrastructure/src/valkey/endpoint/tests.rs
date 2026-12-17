use std::time::Duration;

use rstest::rstest;

use super::{InvalidValkeyUrl, ValkeyEndpoint};

const TIMEOUT: Duration = Duration::from_millis(200);

#[rstest]
#[case("redis://valkey:6379/0")]
#[case("rediss://user:secret@valkey:6380/1")]
fn a_direct_url_is_kept(#[case] url: &str) {
    assert_eq!(
        ValkeyEndpoint::parse(url),
        Ok(ValkeyEndpoint::Direct(url.to_owned()))
    );
}

#[test]
fn a_sentinel_url_lists_its_nodes_and_the_service() {
    let endpoint = ValkeyEndpoint::parse("redis+sentinel://s1:26380,s2/master").unwrap();

    assert_eq!(
        endpoint,
        ValkeyEndpoint::Sentinel {
            nodes: vec!["redis://s1:26380".to_owned(), "redis://s2:26379".to_owned()],
            service: "master".to_owned(),
        }
    );
    assert!(!endpoint.is_tls());
}

#[test]
fn a_tls_sentinel_url_shares_its_credentials_between_the_nodes() {
    let endpoint = ValkeyEndpoint::parse("rediss+sentinel://app:pw@s1,s2:1/master").unwrap();

    assert_eq!(
        endpoint,
        ValkeyEndpoint::Sentinel {
            nodes: vec![
                "rediss://app:pw@s1:26379".to_owned(),
                "rediss://app:pw@s2:1".to_owned()
            ],
            service: "master".to_owned(),
        }
    );
    assert!(endpoint.is_tls());
}

#[rstest]
#[case("http://valkey:6379", InvalidValkeyUrl::Scheme)]
#[case("valkey:6379", InvalidValkeyUrl::Scheme)]
#[case("redis://", InvalidValkeyUrl::Server)]
#[case("rediss://valkey:6379#insecure", InvalidValkeyUrl::Insecure)]
#[case("redis+sentinel://s1", InvalidValkeyUrl::SentinelService)]
#[case("redis+sentinel://s1/", InvalidValkeyUrl::SentinelService)]
#[case("redis+sentinel://s1/a/b", InvalidValkeyUrl::SentinelService)]
#[case("redis+sentinel://s1:x/master", InvalidValkeyUrl::SentinelNodes)]
#[case("redis+sentinel://:1/master", InvalidValkeyUrl::SentinelNodes)]
#[case("redis+sentinel://user@s1/master", InvalidValkeyUrl::SentinelNodes)]
#[case("redis+sentinel://s1?x/master", InvalidValkeyUrl::SentinelNodes)]
fn a_wrong_url_names_its_first_problem(#[case] url: &str, #[case] expected: InvalidValkeyUrl) {
    assert_eq!(ValkeyEndpoint::parse(url), Err(expected));
}

#[test]
fn every_problem_has_a_message() {
    for problem in [
        InvalidValkeyUrl::Scheme,
        InvalidValkeyUrl::Server,
        InvalidValkeyUrl::SentinelNodes,
        InvalidValkeyUrl::SentinelService,
        InvalidValkeyUrl::Insecure,
    ] {
        assert_ne!(problem.to_string(), "");
    }
}

#[test]
fn the_debug_text_hides_the_credentials() {
    let direct = ValkeyEndpoint::parse("rediss://app:hunter2@valkey:6380/0").unwrap();
    let sentinel = ValkeyEndpoint::parse("rediss+sentinel://app:hunter2@s1/master").unwrap();
    let plain = ValkeyEndpoint::parse("redis://valkey:6379/0").unwrap();
    let text = format!("{direct:?} {sentinel:?} {plain:?}");

    assert!(!text.contains("hunter2"), "{text}");
    assert!(text.contains("<redacted>@valkey:6380"), "{text}");
    assert!(text.contains("redis://valkey:6379/0"), "{text}");
}

#[rstest]
#[case("redis://127.0.0.1:1/0", None)]
#[case("rediss://127.0.0.1:1/0", None)]
#[case("rediss://127.0.0.1:1/0", Some(b"not a certificate".as_slice()))]
#[case("redis+sentinel://app:pw@127.0.0.1:1/master", None)]
#[case("rediss+sentinel://app:pw@127.0.0.1:1/master", None)]
#[case("rediss+sentinel://127.0.0.1:1/master", Some(b"not a certificate".as_slice()))]
#[tokio::test]
async fn nothing_listening_is_a_connection_error(#[case] url: &str, #[case] ca: Option<&[u8]>) {
    let endpoint = ValkeyEndpoint::parse(url).unwrap();

    let connected = endpoint.connect(ca, TIMEOUT, TIMEOUT).await;

    assert!(connected.is_err());
}
