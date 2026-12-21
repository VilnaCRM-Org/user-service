use oauth_domain::grant::Grant;
use oauth_domain::scope::Scope;

use super::*;
use crate::fakes::{Fault, Fixture, SETTINGS, confidential, fixture, public, restricted, working};
use crate::token_endpoint::OAuthError;
use crate::token_endpoint::access_token::SigningFailed;

const BASIC_OK: &str = "Basic Q2xpZW50Q3JlZElkOnNlY3JldA==";

fn grant(fixture: &Fixture) -> ClientCredentialsGrant {
    ClientCredentialsGrant::new(
        Arc::clone(&fixture.authenticator),
        Arc::clone(&fixture.issuance),
    )
}

fn request(body: &str, authorization: Option<&str>) -> TokenRequest {
    TokenRequest::parse(Some("application/json"), body.as_bytes(), authorization)
}

#[test]
fn it_serves_client_credentials() {
    assert_eq!(grant(&working(vec![])).grant(), Grant::ClientCredentials);
}

#[tokio::test]
async fn a_confidential_client_gets_an_access_token_without_a_refresh_token() {
    let fixture = working(vec![confidential()]);

    let response = grant(&fixture)
        .respond(&request(
            r#"{"grant_type":"client_credentials"}"#,
            Some(BASIC_OK),
        ))
        .await
        .unwrap();

    let saved = fixture.tokens.saved.lock().unwrap().clone();
    let token = saved.first().unwrap();
    assert_eq!(token.scopes, vec![Scope::Email]);
    assert_eq!(token.user_identifier, None);
    assert_eq!(response.expires_in, 3600);
    assert_eq!(response.refresh_token, None);
    assert_eq!(
        response.access_token,
        format!("signed:ClientCredId:{}:email:3600", token.id)
    );
}

#[tokio::test]
async fn the_scopes_of_the_request_are_granted() {
    let fixture = working(vec![confidential()]);
    let body = r#"{"grant_type":"client_credentials","scope":"profile email"}"#;

    grant(&fixture)
        .respond(&request(body, Some(BASIC_OK)))
        .await
        .unwrap();

    let saved = fixture.tokens.saved.lock().unwrap().clone();
    assert_eq!(
        saved.first().unwrap().scopes,
        vec![Scope::Profile, Scope::Email]
    );
}

#[tokio::test]
async fn a_public_client_is_refused() {
    let fixture = working(vec![public()]);
    let body = r#"{"grant_type":"client_credentials","client_id":"PublicId"}"#;

    assert_eq!(
        grant(&fixture).respond(&request(body, None)).await,
        Err(OAuthError::invalid_client().into())
    );
    assert!(fixture.tokens.saved.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_client_without_the_grant_is_refused() {
    let fixture = working(vec![restricted(Grant::AuthorizationCode, Scope::Email)]);

    assert_eq!(
        grant(&fixture)
            .respond(&request("{}", Some(BASIC_OK)))
            .await,
        Err(OAuthError::invalid_client().into())
    );
}

#[tokio::test]
async fn a_scope_the_client_may_not_have_is_refused() {
    let fixture = working(vec![restricted(Grant::ClientCredentials, Scope::Email)]);

    assert_eq!(
        grant(&fixture)
            .respond(&request(r#"{"scope":"profile"}"#, Some(BASIC_OK)))
            .await,
        Err(OAuthError::invalid_scope("profile").into())
    );
}

#[tokio::test]
async fn a_failing_signer_is_unavailable() {
    let fixture = fixture(vec![confidential()], Fault::Signer, SETTINGS);

    assert_eq!(
        grant(&fixture)
            .respond(&request("{}", Some(BASIC_OK)))
            .await,
        Err(TokenError::Signing(SigningFailed))
    );
}
