use oauth_domain::scope::Scope;

use super::*;
use crate::fakes::confidential;

fn request(body: &str) -> TokenRequest {
    TokenRequest::parse(Some("application/json"), body.as_bytes(), None)
}

fn restricted_to(scope: Scope) -> Client {
    confidential().with_scopes(vec![scope])
}

#[test]
fn no_scope_gives_the_default_scope() {
    assert_eq!(
        resolve(&request("{}"), &confidential()),
        Ok(vec![Scope::Email])
    );
}

#[test]
fn the_scopes_asked_for_are_given_in_order() {
    assert_eq!(
        resolve(&request(r#"{"scope":" profile  email "}"#), &confidential()),
        Ok(vec![Scope::Profile, Scope::Email])
    );
}

#[test]
fn a_blank_scope_is_the_default_scope_as_in_league() {
    assert_eq!(
        resolve(&request(r#"{"scope":" "}"#), &confidential()),
        Ok(vec![Scope::Email])
    );
    assert_eq!(
        resolve(&request(r#"{"scope":""}"#), &restricted_to(Scope::Profile)),
        Err(OAuthError::invalid_scope("email"))
    );
}

#[test]
fn an_unknown_scope_is_refused_by_name() {
    assert_eq!(
        resolve(
            &request(r#"{"scope":"email unknown_scope"}"#),
            &confidential()
        ),
        Err(OAuthError::invalid_scope("unknown_scope"))
    );
}

#[test]
fn a_scope_outside_the_client_is_refused() {
    assert_eq!(
        resolve(
            &request(r#"{"scope":"profile"}"#),
            &restricted_to(Scope::Email)
        ),
        Err(OAuthError::invalid_scope("profile"))
    );
}

#[test]
fn the_default_scope_must_be_one_the_client_may_have() {
    assert_eq!(
        resolve(&request("{}"), &restricted_to(Scope::Profile)),
        Err(OAuthError::invalid_scope("email"))
    );
}

#[test]
fn a_scope_inside_the_client_is_given() {
    assert_eq!(
        resolve(
            &request(r#"{"scope":"email"}"#),
            &restricted_to(Scope::Email)
        ),
        Ok(vec![Scope::Email])
    );
}

#[test]
fn a_scope_that_is_no_text_is_an_invalid_request() {
    assert_eq!(
        resolve(&request(r#"{"scope":["email"]}"#), &confidential()),
        Err(OAuthError::invalid_request("scope"))
    );
}

#[test]
fn a_client_without_scopes_has_what_was_requested() {
    assert_eq!(
        finalize(vec![Scope::Profile], &confidential()),
        Ok(vec![Scope::Profile])
    );
    assert_eq!(finalize(vec![], &confidential()), Ok(vec![]));
}

#[test]
fn a_request_without_scopes_gets_the_scopes_of_the_client() {
    assert_eq!(
        finalize(vec![], &restricted_to(Scope::Profile)),
        Ok(vec![Scope::Profile])
    );
}

#[test]
fn a_scope_that_the_client_may_not_have_is_refused() {
    assert_eq!(
        finalize(vec![Scope::Profile], &restricted_to(Scope::Email)),
        Err(OAuthError::invalid_scope("profile"))
    );
    assert_eq!(
        finalize(vec![Scope::Email], &restricted_to(Scope::Email)),
        Ok(vec![Scope::Email])
    );
}

#[test]
fn a_list_of_scopes_skips_blank_items() {
    assert_eq!(
        parse(" email  profile "),
        Ok(vec![Scope::Email, Scope::Profile])
    );
    assert_eq!(parse(""), Ok(vec![]));
}
