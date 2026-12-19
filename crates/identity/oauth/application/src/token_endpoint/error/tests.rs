use oauth_domain::repository::OAuthStoreError;
use rstest::rstest;

use super::*;

#[test]
fn an_invalid_request_names_the_parameter() {
    let error = OAuthError::invalid_request("client_id");

    assert_eq!(error.status(), 400);
    assert_eq!(error.error(), "invalid_request");
    assert_eq!(
        error.message(),
        "The request is missing a required parameter, includes an invalid parameter value, \
         includes a parameter more than once, or is otherwise malformed."
    );
    assert_eq!(error.hint(), Some("Check the `client_id` parameter"));
}

#[test]
fn an_invalid_client_has_no_hint() {
    let error = OAuthError::invalid_client();

    assert_eq!(error.status(), 401);
    assert_eq!(error.error(), "invalid_client");
    assert_eq!(error.message(), "Client authentication failed");
    assert_eq!(error.hint(), None);
}

#[test]
fn an_unsupported_grant_type_asks_for_the_parameters() {
    let error = OAuthError::unsupported_grant_type();

    assert_eq!(error.status(), 400);
    assert_eq!(error.error(), "unsupported_grant_type");
    assert_eq!(
        error.message(),
        "The authorization grant type is not supported by the authorization server."
    );
    assert_eq!(
        error.hint(),
        Some("Check that all required parameters have been provided")
    );
}

#[test]
fn an_invalid_scope_names_the_scope_or_asks_for_one() {
    let named = OAuthError::invalid_scope("unknown_scope");
    let empty = OAuthError::invalid_scope("");

    assert_eq!(named.error(), "invalid_scope");
    assert_eq!(
        named.message(),
        "The requested scope is invalid, unknown, or malformed"
    );
    assert_eq!(named.hint(), Some("Check the `unknown_scope` scope"));
    assert_eq!(
        empty.hint(),
        Some("Specify a scope in the request or set a default scope")
    );
}

#[rstest]
#[case("a<b>", "a&lt;b&gt;")]
#[case("\"q\" 'p'", "&quot;q&quot; &#039;p&#039;")]
#[case("a&b", "a&amp;b")]
#[case("a&amp;b", "a&amp;b")]
#[case("&#65; &#x41; &#X4a;", "&#65; &#x41; &#X4a;")]
#[case("&#;", "&amp;#;")]
#[case("&#x;", "&amp;#x;")]
#[case("&;", "&amp;;")]
#[case("&name", "&amp;name")]
#[case("&bad name;", "&amp;bad name;")]
fn the_scope_in_the_hint_is_escaped_like_htmlspecialchars(
    #[case] scope: &str,
    #[case] escaped: &str,
) {
    assert_eq!(
        OAuthError::invalid_scope(scope).hint(),
        Some(format!("Check the `{escaped}` scope").as_str())
    );
}

#[test]
fn a_failed_store_is_unavailable() {
    assert_eq!(TokenError::from(OAuthStoreError), TokenError::Unavailable);
}

#[test]
fn the_errors_describe_themselves() {
    assert_eq!(
        OAuthError::invalid_client().to_string(),
        "invalid_client: Client authentication failed"
    );
    assert_eq!(
        TokenError::Unavailable.to_string(),
        "the token endpoint could not answer"
    );
    assert_eq!(
        TokenError::from(OAuthError::invalid_client()).to_string(),
        "invalid_client: Client authentication failed"
    );
}

#[test]
fn an_invalid_request_may_carry_its_own_hint() {
    let error = OAuthError::invalid_request_hint("Authorization code malformed");

    assert_eq!(error.status(), 400);
    assert_eq!(error.error(), "invalid_request");
    assert_eq!(error.hint(), Some("Authorization code malformed"));
    assert_eq!(error.redirect(), None);
}

#[test]
fn an_invalid_grant_explains_what_is_wrong_with_the_grant() {
    let error = OAuthError::invalid_grant("Authorization code has expired");

    assert_eq!(error.status(), 400);
    assert_eq!(error.error(), "invalid_grant");
    assert_eq!(
        error.message(),
        "The provided authorization grant (e.g., authorization code, resource owner credentials) \
         or refresh token is invalid, expired, revoked, does not match the redirection URI used \
         in the authorization request, or was issued to another client."
    );
    assert_eq!(error.hint(), Some("Authorization code has expired"));
}

#[test]
fn an_access_denied_is_answered_as_a_redirect() {
    let error = OAuthError::access_denied("The user denied the request", "https://a.b?".to_owned());

    assert_eq!(error.status(), 401);
    assert_eq!(error.error(), "access_denied");
    assert_eq!(
        error.message(),
        "The resource owner or authorization server denied the request."
    );
    assert_eq!(error.redirect(), Some("https://a.b?"));
}

#[test]
fn any_error_can_be_answered_as_a_redirect() {
    let error = OAuthError::invalid_scope("x").with_redirect("https://a.b?".to_owned());

    assert_eq!(error.error(), "invalid_scope");
    assert_eq!(error.redirect(), Some("https://a.b?"));
}

#[test]
fn an_invalid_refresh_token_is_an_invalid_grant_with_its_own_message() {
    let error = OAuthError::invalid_refresh_token("Token has expired");

    assert_eq!(error.status(), 400);
    assert_eq!(error.error(), "invalid_grant");
    assert_eq!(error.message(), "The refresh token is invalid.");
    assert_eq!(error.hint(), Some("Token has expired"));
    assert_eq!(error.redirect(), None);
}
