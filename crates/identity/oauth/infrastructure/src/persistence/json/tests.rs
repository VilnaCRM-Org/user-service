use oauth_domain::client::RedirectUri;
use oauth_domain::grant::Grant;
use oauth_domain::scope::Scope;

use super::{
    decode_grants, decode_redirect_uris, decode_scopes, encode, encode_grants,
    encode_redirect_uris, encode_scopes,
};

#[test]
fn a_list_is_a_json_array_of_strings() {
    assert_eq!(encode(["a", "b\"c"]), r#"["a","b\"c"]"#);
    assert_eq!(encode([]), "[]");
}

#[test]
fn grants_scopes_and_uris_round_trip() {
    let grants = vec![Grant::AuthorizationCode, Grant::RefreshToken];
    let scopes = vec![Scope::Email, Scope::Profile];
    let uris = vec![RedirectUri::parse("https://example.com").unwrap()];

    assert_eq!(
        encode_grants(&grants),
        r#"["authorization_code","refresh_token"]"#
    );
    assert_eq!(
        decode_grants(Some(&encode_grants(&grants))).unwrap(),
        grants
    );
    assert_eq!(
        decode_scopes(Some(&encode_scopes(&scopes))).unwrap(),
        scopes
    );
    assert_eq!(
        decode_redirect_uris(Some(&encode_redirect_uris(&uris))).unwrap(),
        uris
    );
}

#[test]
fn null_and_an_empty_array_are_an_empty_list() {
    assert_eq!(decode_grants(None).unwrap(), Vec::new());
    assert_eq!(decode_scopes(Some("null")).unwrap(), Vec::new());
    assert_eq!(decode_redirect_uris(Some("[]")).unwrap(), Vec::new());
}

#[test]
fn what_the_model_no_longer_knows_is_dropped() {
    assert_eq!(
        decode_grants(Some(r#"["authorization_code","password","implicit"]"#)).unwrap(),
        vec![Grant::AuthorizationCode]
    );
    assert_eq!(
        decode_scopes(Some(r#"["email","admin"]"#)).unwrap(),
        vec![Scope::Email]
    );
    assert_eq!(
        decode_redirect_uris(Some(r#"["", "a b"]"#)).unwrap(),
        Vec::new()
    );
}

#[test]
fn a_list_of_grants_or_scopes_that_is_all_unknown_is_an_error_not_an_empty_list() {
    assert!(decode_grants(Some(r#"["implicit","password"]"#)).is_err());
    assert!(decode_scopes(Some(r#"["admin"]"#)).is_err());
}

#[test]
fn text_that_is_not_a_list_of_strings_is_an_error() {
    assert!(decode_grants(Some("{")).is_err());
    assert!(decode_scopes(Some(r#"{"a":1}"#)).is_err());
    assert!(decode_redirect_uris(Some("[1]")).is_err());
}
