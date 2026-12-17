use rstest::rstest;

use super::{Client, ClientId, InvalidClientId, InvalidRedirectUri, RedirectUri};
use crate::grant::Grant;
use crate::scope::Scope;
use crate::secret::ClientSecretHash;

fn client() -> Client {
    Client::new(
        ClientId::parse("ClientCredId").unwrap(),
        "Name".to_owned(),
        None,
    )
}

#[rstest]
#[case::hex("dc0bc6323f16fecd4224a3860ca894c5")]
#[case::readable("ClientCredId")]
#[case::separators("a-b_c.d")]
#[case::one_character("a")]
fn accepts_a_client_id(#[case] value: &str) {
    let id = ClientId::parse(value).unwrap();

    assert_eq!(id.as_str(), value);
    assert_eq!(id.to_string(), value);
}

#[rstest]
#[case::empty("")]
#[case::too_long("dc0bc6323f16fecd4224a3860ca894c5a")]
#[case::space("a b")]
#[case::slash("a/b")]
#[case::non_ascii("é")]
fn rejects_every_other_client_id(#[case] value: &str) {
    assert_eq!(
        ClientId::parse(value).unwrap_err(),
        InvalidClientId {
            value: value.to_owned()
        }
    );
}

#[test]
fn the_longest_client_id_has_32_characters() {
    assert!(ClientId::parse(&"a".repeat(32)).is_ok());
}

#[test]
fn a_redirect_uri_is_kept_as_it_is() {
    assert_eq!(
        RedirectUri::parse("https://example.com/cb?x=1")
            .unwrap()
            .as_str(),
        "https://example.com/cb?x=1"
    );
}

#[rstest]
#[case::empty("")]
#[case::space("https://example.com/a b")]
#[case::newline("https://example.com\n")]
#[case::control("https://example.com\u{7}")]
fn rejects_a_redirect_uri_with_whitespace_or_nothing(#[case] value: &str) {
    let error = RedirectUri::parse(value).unwrap_err();

    assert_eq!(
        error,
        InvalidRedirectUri {
            value: value.to_owned()
        }
    );
    assert_eq!(
        error.to_string(),
        format!("`{value}` is not a redirect URI")
    );
}

#[test]
fn a_new_client_is_active_unrestricted_and_public() {
    let client = client();

    assert!(client.active);
    assert!(!client.allow_plain_text_pkce);
    assert!(!client.is_confidential());
    assert_eq!(client.redirect_uris, Vec::new());
    assert_eq!(client.grants, Vec::new());
    assert_eq!(client.scopes, Vec::new());
}

#[test]
fn a_client_with_a_secret_is_confidential() {
    let hash = ClientSecretHash::parse(&"a".repeat(64)).unwrap();

    let client = Client::new(ClientId::parse("c").unwrap(), "n".to_owned(), Some(hash));

    assert!(client.is_confidential());
}

#[test]
fn a_client_without_grants_supports_every_grant() {
    let client = client();

    assert!(
        Grant::ALL
            .into_iter()
            .all(|grant| client.supports_grant(grant))
    );
}

#[test]
fn a_client_with_grants_supports_only_those() {
    let client = client().with_grants(vec![Grant::AuthorizationCode, Grant::RefreshToken]);

    assert!(client.supports_grant(Grant::AuthorizationCode));
    assert!(client.supports_grant(Grant::RefreshToken));
    assert!(!client.supports_grant(Grant::ClientCredentials));
}

#[test]
fn a_client_without_scopes_permits_every_scope() {
    let client = client();

    assert!(
        Scope::AVAILABLE
            .into_iter()
            .all(|scope| client.permits_scope(scope))
    );
}

#[test]
fn a_client_with_scopes_permits_only_those() {
    let client = client().with_scopes(vec![Scope::Email]);

    assert!(client.permits_scope(Scope::Email));
    assert!(!client.permits_scope(Scope::Profile));
}

#[test]
fn a_redirect_uri_matches_only_as_a_whole() {
    let client =
        client().with_redirect_uris(vec![RedirectUri::parse("https://example.com").unwrap()]);

    assert!(client.has_redirect_uri("https://example.com"));
    assert!(!client.has_redirect_uri("https://example.com/"));
    assert!(!client.has_redirect_uri("https://example.org"));
}

#[test]
fn a_client_without_redirect_uris_matches_none() {
    assert!(!client().has_redirect_uri("https://example.com"));
}
