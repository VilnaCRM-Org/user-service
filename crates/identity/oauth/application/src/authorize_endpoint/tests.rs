use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oauth_domain::client::RedirectUri;
use oauth_domain::grant::Grant;
use oauth_domain::scope::Scope;
use test_support::clock::FakeClock;

use super::*;
use crate::fakes::{confidential, now, public};
use crate::fakes_authorization::{Faults, Server, parameter, server, working_server};

const OWNER: &str = "owner@example.com";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

fn owner() -> ResourceOwner {
    ResourceOwner::new(OWNER.to_owned())
}

fn query(text: &str) -> TokenRequest {
    TokenRequest::parse(None, text.as_bytes(), None)
}

fn request(client: &str, extra: &str) -> TokenRequest {
    query(&format!(
        "response_type=code&client_id={client}&redirect_uri=https%3A%2F%2Fexample.com{extra}"
    ))
}

fn public_client() -> Client {
    public().with_redirect_uris(vec![RedirectUri::parse("https://example.com").unwrap()])
}

fn server_of(clients: Vec<Client>) -> Server {
    working_server(clients)
}

fn error_of(result: Result<String, TokenError>) -> OAuthError {
    match result.unwrap_err() {
        TokenError::OAuth(error) => error,
        TokenError::Unavailable | TokenError::Signing(_) => {
            panic!("an RFC 6749 error was expected")
        }
    }
}

#[tokio::test]
async fn the_owner_gets_a_code_for_ten_minutes() {
    let server = server_of(vec![confidential()]);

    let location = server
        .endpoint
        .authorize(&request("ClientCredId", "&state=xyz"), &owner())
        .await
        .unwrap();

    assert!(
        location.starts_with("https://example.com?code="),
        "{location}"
    );
    assert_eq!(parameter(&location, "state").as_deref(), Some("xyz"));
    let sealed = parameter(&location, "code").unwrap();
    let payload: serde_json::Value =
        serde_json::from_str(sealed.strip_prefix("oauth-authorization-code~").unwrap()).unwrap();
    let stored = server.codes.stored.lock().unwrap().clone();
    let code = stored.first().unwrap();
    assert_eq!(
        code.expiry,
        now().checked_add(Duration::from_mins(10)).unwrap()
    );
    assert_eq!(code.user_identifier.as_deref(), Some(OWNER));
    assert_eq!(code.scopes, vec![Scope::Email]);
    assert_eq!(code.client.as_str(), "ClientCredId");
    assert!(!code.revoked);
    assert_eq!(payload["client_id"], "ClientCredId");
    assert_eq!(payload["redirect_uri"], "https://example.com");
    assert_eq!(payload["auth_code_id"], code.id.as_str());
    assert_eq!(payload["scopes"], serde_json::json!(["email"]));
    assert_eq!(payload["user_id"], OWNER);
    assert_eq!(
        payload["expire_time"],
        now().duration_since(UNIX_EPOCH).unwrap().as_secs() + 600
    );
    assert_eq!(payload["code_challenge"], serde_json::Value::Null);
    assert_eq!(payload["code_challenge_method"], serde_json::Value::Null);
}

#[tokio::test]
async fn without_a_state_the_redirect_has_none() {
    let server = server_of(vec![confidential()]);

    let location = server
        .endpoint
        .authorize(&request("ClientCredId", ""), &owner())
        .await
        .unwrap();

    assert_eq!(parameter(&location, "state"), None);
}

#[tokio::test]
async fn without_a_redirect_uri_the_only_registered_one_is_used() {
    let server = server_of(vec![confidential()]);

    let location = server
        .endpoint
        .authorize(
            &query("response_type=code&client_id=ClientCredId"),
            &owner(),
        )
        .await
        .unwrap();

    assert!(location.starts_with("https://example.com?code="));
    let sealed = parameter(&location, "code").unwrap();
    let payload: serde_json::Value =
        serde_json::from_str(sealed.strip_prefix("oauth-authorization-code~").unwrap()).unwrap();
    assert_eq!(payload["redirect_uri"], serde_json::Value::Null);
}

#[tokio::test]
async fn the_challenge_travels_in_the_code() {
    let server = server_of(vec![public_client()]);

    let location = server
        .endpoint
        .authorize(
            &request(
                "PublicId",
                &format!("&code_challenge={CHALLENGE}&code_challenge_method=S256"),
            ),
            &owner(),
        )
        .await
        .unwrap();

    let sealed = parameter(&location, "code").unwrap();
    let payload: serde_json::Value =
        serde_json::from_str(sealed.strip_prefix("oauth-authorization-code~").unwrap()).unwrap();
    assert_eq!(payload["code_challenge"], CHALLENGE);
    assert_eq!(payload["code_challenge_method"], "S256");
}

#[tokio::test]
async fn a_request_that_the_grant_does_not_answer_is_an_unsupported_grant_type() {
    let server = server_of(vec![confidential()]);

    for text in [
        "response_type=token&client_id=ClientCredId",
        "response_type=invalid&client_id=ClientCredId",
        "response_type=code",
    ] {
        let error = error_of(server.endpoint.authorize(&query(text), &owner()).await);

        assert_eq!(error, OAuthError::unsupported_grant_type());
    }
}

#[tokio::test]
async fn a_blank_client_id_is_an_invalid_request() {
    let server = server_of(vec![confidential()]);

    let error = error_of(
        server
            .endpoint
            .authorize(&query("response_type=code&client_id="), &owner())
            .await,
    );

    assert_eq!(error, OAuthError::invalid_request("client_id"));
}

#[tokio::test]
async fn an_unknown_or_malformed_client_is_an_invalid_client() {
    let server = server_of(vec![confidential()]);

    for client in ["InvalidClientId", "no%20space%20allowed"] {
        let error = error_of(
            server
                .endpoint
                .authorize(&request(client, ""), &owner())
                .await,
        );

        assert_eq!(error, OAuthError::invalid_client());
    }
}

#[tokio::test]
async fn an_inactive_client_is_refused_like_an_unknown_one() {
    let mut client = public_client();
    client.active = false;
    let server = server_of(vec![client]);

    let error = error_of(
        server
            .endpoint
            .authorize(&request("PublicId", ""), &owner())
            .await,
    );

    assert_eq!(error, OAuthError::invalid_client());
    assert_eq!(error.redirect(), None);
    assert!(server.codes.stored.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_client_that_may_not_use_the_authorization_code_grant_is_refused() {
    let client = public_client().with_grants(vec![Grant::ClientCredentials, Grant::RefreshToken]);
    let server = server_of(vec![client]);

    let error = error_of(
        server
            .endpoint
            .authorize(&request("PublicId", ""), &owner())
            .await,
    );

    assert_eq!(error, OAuthError::invalid_client());
    assert_eq!(error.redirect(), None);
    assert!(server.codes.stored.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_client_without_any_grant_is_refused_at_the_authorization_endpoint() {
    let client = public_client().with_grants(Vec::new());
    let server = server_of(vec![client]);

    let error = error_of(
        server
            .endpoint
            .authorize(&request("PublicId", ""), &owner())
            .await,
    );

    assert_eq!(error, OAuthError::invalid_client());
    assert_eq!(error.redirect(), None);
    assert!(server.codes.stored.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_client_that_lists_the_authorization_code_grant_is_served() {
    let client = confidential().with_grants(vec![Grant::AuthorizationCode]);
    let server = server_of(vec![client]);

    let uri = server
        .endpoint
        .authorize(&request("ClientCredId", ""), &owner())
        .await
        .unwrap();

    assert!(uri.contains("code="), "{uri}");
}

#[tokio::test]
async fn a_failing_registry_is_unavailable() {
    let server = server(
        vec![confidential()],
        Arc::new(consent::ImplicitConsent),
        Faults {
            registry: true,
            ..Faults::default()
        },
    );

    let result = server
        .endpoint
        .authorize(&request("ClientCredId", ""), &owner())
        .await;

    assert_eq!(result, Err(TokenError::Unavailable));
}

#[tokio::test]
async fn a_request_the_owner_denies_is_answered_to_the_client() {
    let server = server(
        vec![confidential()],
        Arc::new(consent::DeniedConsent),
        Faults::default(),
    );

    let with_state = error_of(
        server
            .endpoint
            .authorize(&request("ClientCredId", "&state=xyz"), &owner())
            .await,
    );
    let without = error_of(
        server
            .endpoint
            .authorize(&request("ClientCredId", ""), &owner())
            .await,
    );

    assert_eq!(with_state.error(), "access_denied");
    assert_eq!(with_state.hint(), Some("The user denied the request"));
    assert_eq!(with_state.redirect(), Some("https://example.com?state=xyz"));
    assert_eq!(without.redirect(), Some("https://example.com?"));
    assert!(server.codes.stored.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_plain_method_needs_a_client_that_allows_it() {
    let server = server_of(vec![confidential()]);
    let plain = format!("&code_challenge={CHALLENGE}&code_challenge_method=plain");

    let refused = error_of(
        server
            .endpoint
            .authorize(&request("ClientCredId", &plain), &owner())
            .await,
    );

    assert_eq!(
        refused,
        OAuthError::invalid_request_hint(
            "Plain code challenge method is not allowed for this client"
        )
    );
}

#[tokio::test]
async fn a_client_that_allows_the_plain_method_may_use_it() {
    let mut allowing = confidential();
    allowing.allow_plain_text_pkce = true;
    let server = server_of(vec![allowing]);
    let plain = format!("&code_challenge={CHALLENGE}");

    let location = server
        .endpoint
        .authorize(&request("ClientCredId", &plain), &owner())
        .await
        .unwrap();

    let sealed = parameter(&location, "code").unwrap();
    assert!(sealed.contains(r#""code_challenge_method":"plain""#));
}

#[tokio::test]
async fn the_validation_errors_of_league_pass_through() {
    let server = server_of(vec![confidential(), public_client()]);

    let scope = error_of(
        server
            .endpoint
            .authorize(&request("ClientCredId", "&scope=unknown_scope"), &owner())
            .await,
    );
    let challenge = error_of(
        server
            .endpoint
            .authorize(&request("PublicId", ""), &owner())
            .await,
    );

    assert_eq!(scope.error(), "invalid_scope");
    assert_eq!(scope.redirect(), Some("https://example.com?"));
    assert_eq!(challenge.error(), "invalid_request");
}

#[tokio::test]
async fn a_failing_store_a_failing_sealer_and_a_broken_clock_are_unavailable() {
    for faults in [
        Faults {
            codes: true,
            ..Faults::default()
        },
        Faults {
            sealer: true,
            ..Faults::default()
        },
    ] {
        let server = server(
            vec![confidential()],
            Arc::new(consent::ImplicitConsent),
            faults,
        );

        let result = server
            .endpoint
            .authorize(&request("ClientCredId", ""), &owner())
            .await;

        assert_eq!(result, Err(TokenError::Unavailable));
    }
}

#[tokio::test]
async fn a_lifetime_beyond_the_calendar_is_unavailable() {
    let server = server_of(vec![confidential()]);
    let endpoint = AuthorizeEndpoint::new(server.ports.clone(), Duration::MAX);

    let result = endpoint
        .authorize(&request("ClientCredId", ""), &owner())
        .await;

    assert_eq!(result, Err(TokenError::Unavailable));
}

#[tokio::test]
async fn a_clock_before_the_epoch_is_unavailable() {
    let server = server_of(vec![confidential()]);
    let before = SystemTime::UNIX_EPOCH
        .checked_sub(Duration::from_hours(1))
        .unwrap();
    let ports = AuthorizePorts {
        clock: Arc::new(FakeClock::at(before)),
        ..server.ports.clone()
    };

    let result = AuthorizeEndpoint::new(ports, Duration::from_mins(10))
        .authorize(&request("ClientCredId", ""), &owner())
        .await;

    assert_eq!(result, Err(TokenError::Unavailable));
}
