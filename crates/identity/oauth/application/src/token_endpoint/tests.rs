use std::sync::Arc;

use oauth_domain::grant::Grant;

use super::*;
use crate::fakes::{confidential, working};
use crate::grant::client_credentials::ClientCredentialsGrant;

const BASIC_OK: &str = "Basic Q2xpZW50Q3JlZElkOnNlY3JldA==";

fn endpoint() -> TokenEndpoint {
    let fixture = working(vec![confidential()]);
    TokenEndpoint::new(vec![Arc::new(ClientCredentialsGrant::new(
        Arc::clone(&fixture.authenticator),
        Arc::clone(&fixture.issuance),
    ))])
}

fn request(body: &str) -> TokenRequest {
    TokenRequest::parse(Some("application/json"), body.as_bytes(), Some(BASIC_OK))
}

#[tokio::test]
async fn the_grant_type_selects_the_handler() {
    let response = endpoint()
        .respond(&request(r#"{"grant_type":"client_credentials"}"#))
        .await
        .unwrap();

    assert_eq!(response.expires_in, 3600);
}

#[tokio::test]
async fn every_other_grant_type_is_unsupported() {
    for body in [
        r#"{"grant_type":"password","username":"u","password":"p"}"#,
        r#"{"grant_type":"invalidGrant"}"#,
        r#"{"grant_type":"implicit"}"#,
        r#"{"grant_type":"authorization_code"}"#,
        r#"{"grant_type":"refresh_token"}"#,
        r#"{"grant_type":"Client_Credentials"}"#,
        r#"{"grant_type":["client_credentials"]}"#,
        r#"{"grant_type":""}"#,
        "{}",
    ] {
        assert_eq!(
            endpoint().respond(&request(body)).await,
            Err(OAuthError::unsupported_grant_type().into()),
            "{body}"
        );
    }
}

#[test]
fn the_password_grant_cannot_be_named() {
    assert!(Grant::parse("password").is_err());
}

#[tokio::test]
async fn a_later_handler_of_a_grant_replaces_the_earlier() {
    let first = working(vec![]);
    let second = working(vec![confidential()]);
    let handler = |fixture: &crate::fakes::Fixture| -> Arc<dyn GrantHandler> {
        Arc::new(ClientCredentialsGrant::new(
            Arc::clone(&fixture.authenticator),
            Arc::clone(&fixture.issuance),
        ))
    };
    let endpoint = TokenEndpoint::new(vec![handler(&first), handler(&second)]);

    assert!(
        endpoint
            .respond(&request(r#"{"grant_type":"client_credentials"}"#))
            .await
            .is_ok()
    );
}
