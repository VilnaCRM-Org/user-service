use oauth_domain::client::RedirectUri;

use super::*;
use crate::fakes::{confidential, public};

const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

fn query(text: &str) -> TokenRequest {
    TokenRequest::parse(None, text.as_bytes(), None)
}

fn uris(uris: &[&str]) -> Vec<RedirectUri> {
    uris.iter()
        .map(|uri| RedirectUri::parse(uri).unwrap())
        .collect()
}

fn public_with_uri() -> Client {
    public().with_redirect_uris(uris(&["https://example.com"]))
}

fn error_of(result: Result<AuthorizationRequest, OAuthError>) -> OAuthError {
    result.unwrap_err()
}

#[test]
fn only_a_code_request_with_a_client_is_answered() {
    assert!(is_code_request(&query("response_type=code&client_id=c")));
    assert!(is_code_request(&query("response_type=code&client_id=")));
    assert!(!is_code_request(&query("response_type=token&client_id=c")));
    assert!(!is_code_request(&query("response_type=code")));
    assert!(!is_code_request(&query("response_type[]=code&client_id=c")));
    assert!(!is_code_request(&query("client_id=c")));
}

#[test]
fn the_client_id_is_trimmed_and_required() {
    assert_eq!(client_id(&query("client_id=%20abc%20")), Ok("abc"));
    assert_eq!(
        client_id(&query("client_id=%20")),
        Err(OAuthError::invalid_request("client_id"))
    );
    assert_eq!(
        client_id(&query("client_id[]=a")),
        Err(OAuthError::invalid_request("client_id"))
    );
}

#[test]
fn a_valid_request_of_a_confidential_client() {
    let request = validate(
        &query("redirect_uri=https%3A%2F%2Fexample.com&state=xyz&scope=profile%20email"),
        confidential(),
    )
    .unwrap();

    assert_eq!(request.scopes, vec![Scope::Profile, Scope::Email]);
    assert_eq!(request.redirect_uri.as_deref(), Some("https://example.com"));
    assert_eq!(request.answer_uri, "https://example.com");
    assert_eq!(request.state.as_deref(), Some("xyz"));
    assert_eq!(request.challenge, None);
}

#[test]
fn the_default_scope_is_asked_for_when_none_is_named() {
    for text in [
        "redirect_uri=https%3A%2F%2Fexample.com",
        "redirect_uri=https%3A%2F%2Fexample.com&scope=%20",
    ] {
        let request = validate(&query(text), confidential()).unwrap();

        assert_eq!(request.scopes, vec![Scope::Email]);
    }
}

#[test]
fn an_unregistered_redirect_uri_is_an_invalid_client() {
    let error = error_of(validate(
        &query("redirect_uri=https%3A%2F%2Fevil.example.com"),
        confidential(),
    ));

    assert_eq!(error, OAuthError::invalid_client());
}

#[test]
fn the_only_registered_uri_stands_in_for_a_missing_one() {
    let request = validate(&query(""), confidential()).unwrap();

    assert_eq!(request.redirect_uri, None);
    assert_eq!(request.answer_uri, "https://example.com");
}

#[test]
fn a_missing_redirect_uri_needs_exactly_one_registered() {
    let two = confidential().with_redirect_uris(uris(&["https://a.example", "https://b.example"]));
    let none = confidential().with_redirect_uris(Vec::new());

    assert_eq!(
        error_of(validate(&query(""), two)),
        OAuthError::invalid_client()
    );
    assert_eq!(
        error_of(validate(&query(""), none)),
        OAuthError::invalid_client()
    );
}

#[test]
fn a_state_that_is_no_text_is_an_invalid_request() {
    let error = error_of(validate(
        &query("redirect_uri=https%3A%2F%2Fexample.com&state[]=a"),
        confidential(),
    ));

    assert_eq!(error, OAuthError::invalid_request("state"));
}

#[test]
fn an_unknown_scope_is_answered_to_the_redirect_uri_with_the_state() {
    let with_state = error_of(validate(
        &query("redirect_uri=https%3A%2F%2Fexample.com&scope=unknown_scope&state=a%20b"),
        confidential(),
    ));
    let without = error_of(validate(&query("scope=email%20unknown"), confidential()));

    assert_eq!(with_state.error(), "invalid_scope");
    assert_eq!(with_state.hint(), Some("Check the `unknown_scope` scope"));
    assert_eq!(with_state.redirect(), Some("https://example.com?state=a+b"));
    assert_eq!(without.redirect(), Some("https://example.com?"));
}

#[test]
fn a_public_client_must_send_a_challenge() {
    let error = error_of(validate(&query(""), public_with_uri()));

    assert_eq!(
        error,
        OAuthError::invalid_request_hint("Code challenge must be provided for public clients")
    );
}

#[test]
fn the_method_defaults_to_plain() {
    let request = validate(
        &query(&format!("code_challenge={CHALLENGE}")),
        public_with_uri(),
    )
    .unwrap();

    assert_eq!(
        request.challenge,
        Some(Challenge {
            value: CHALLENGE.to_owned(),
            method: ChallengeMethod::Plain,
        })
    );
}

#[test]
fn a_named_method_is_used() {
    let request = validate(
        &query(&format!(
            "code_challenge={CHALLENGE}&code_challenge_method=S256"
        )),
        confidential(),
    )
    .unwrap();

    assert_eq!(request.challenge.unwrap().method, ChallengeMethod::S256);
}

#[test]
fn an_unknown_method_lists_the_known_ones() {
    let error = error_of(validate(
        &query(&format!(
            "code_challenge={CHALLENGE}&code_challenge_method=invalid"
        )),
        confidential(),
    ));

    assert_eq!(
        error,
        OAuthError::invalid_request_hint("Code challenge method must be one of `S256`, `plain`")
    );
}

#[test]
fn a_malformed_challenge_is_an_invalid_request() {
    let error = error_of(validate(&query("code_challenge=invalid"), confidential()));

    assert_eq!(
        error,
        OAuthError::invalid_request_hint(
            "Code challenge must follow the specifications of RFC-7636."
        )
    );
}

#[test]
fn a_challenge_that_is_no_text_is_an_invalid_request() {
    let error = error_of(validate(&query("code_challenge[]=a"), confidential()));

    assert_eq!(error, OAuthError::invalid_request("code_challenge"));
}
