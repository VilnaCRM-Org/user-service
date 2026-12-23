use std::time::SystemTime;

use oauth_domain::client::RedirectUri;
use oauth_domain::code::AuthorizationCode;
use oauth_domain::token::RefreshToken;
use serde_json::{Value, json};
use test_support::clock::FakeClock;

use super::*;
use crate::authorize_endpoint::consent::ImplicitConsent;
use crate::authorize_endpoint::owner::{Account, ResourceOwner};
use crate::fakes::{client_id, confidential, now, public, restricted};
use crate::fakes_authorization::{Faults, Server, parameter, server, working_server};
use crate::token_endpoint::access_token::SigningFailed;

const OWNER: &str = "owner@example.com";
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const SECRET_AUTH: &str = "Basic Q2xpZW50Q3JlZElkOnNlY3JldA==";

fn public_client() -> Client {
    public().with_redirect_uris(vec![RedirectUri::parse("https://example.com").unwrap()])
}

fn other_client() -> Client {
    let mut other = confidential();
    other.id = client_id("OtherId");
    other
}

fn server_of(clients: Vec<Client>) -> Server {
    working_server(clients)
}

fn query(text: &str) -> TokenRequest {
    TokenRequest::parse(None, text.as_bytes(), None)
}

/// The sealed code that the authorization endpoint issues for `client` with the extra query.
async fn code(server: &Server, client: &str, extra: &str) -> String {
    let location = server
        .endpoint
        .authorize(
            &query(&format!(
                "response_type=code&client_id={client}&redirect_uri=https%3A%2F%2Fexample.com{extra}"
            )),
            &ResourceOwner::new(OWNER.to_owned()),
        )
        .await
        .unwrap();
    parameter(&location, "code").unwrap()
}

fn body(fields: &Value) -> TokenRequest {
    TokenRequest::parse(
        Some("application/json"),
        fields.to_string().as_bytes(),
        Some(SECRET_AUTH),
    )
}

fn redeem(code: &str, extra: &Value) -> TokenRequest {
    let mut fields = json!({
        "grant_type": "authorization_code",
        "code": code,
        "redirect_uri": "https://example.com",
    });
    if let (Some(fields), Some(extra)) = (fields.as_object_mut(), extra.as_object()) {
        fields.extend(extra.clone());
    }
    body(&fields)
}

fn public_redeem(code: &str, extra: &Value) -> TokenRequest {
    let mut fields = json!({
        "grant_type": "authorization_code",
        "client_id": "PublicId",
        "code": code,
        "redirect_uri": "https://example.com",
    });
    if let (Some(fields), Some(extra)) = (fields.as_object_mut(), extra.as_object()) {
        fields.extend(extra.clone());
    }
    TokenRequest::parse(
        Some("application/json"),
        fields.to_string().as_bytes(),
        None,
    )
}

fn error_of(result: Result<TokenResponse, TokenError>) -> OAuthError {
    match result.unwrap_err() {
        TokenError::OAuth(error) => error,
        TokenError::Unavailable | TokenError::Signing(_) => {
            panic!("an RFC 6749 error was expected")
        }
    }
}

/// A sealed code that carries `payload` and is stored as `stored`.
fn crafted(server: &Server, payload: &Value, stored: Option<AuthorizationCode>) -> String {
    if let Some(code) = stored {
        server.codes.stored.lock().unwrap().push(code);
    }
    format!("oauth-authorization-code~{payload}")
}

fn stored_code(id: &str) -> AuthorizationCode {
    AuthorizationCode::new(
        TokenId::parse(id).unwrap(),
        now().checked_add(Duration::from_mins(10)).unwrap(),
        client_id("ClientCredId"),
        Some(OWNER.to_owned()),
        vec![Scope::Email],
    )
}

fn payload(id: &str) -> Value {
    json!({
        "client_id": "ClientCredId",
        "redirect_uri": "https://example.com",
        "auth_code_id": id,
        "scopes": ["email"],
        "user_id": OWNER,
        "expire_time": now().duration_since(UNIX_EPOCH).unwrap().as_secs().saturating_add(600),
        "code_challenge": null,
        "code_challenge_method": null,
    })
}

#[test]
fn it_serves_the_authorization_code_grant() {
    assert_eq!(server_of(vec![]).grant.grant(), Grant::AuthorizationCode);
}

#[tokio::test]
async fn a_code_is_redeemed_for_an_access_token_and_a_refresh_token() {
    let server = server_of(vec![confidential()]);
    let code = code(&server, "ClientCredId", "").await;

    let response = server
        .grant
        .respond(&redeem(&code, &json!({})))
        .await
        .unwrap();

    let saved = server.fixture.tokens.saved.lock().unwrap().clone();
    let access = saved.first().unwrap();
    assert_eq!(access.user_identifier.as_deref(), Some(OWNER));
    assert_eq!(access.scopes, vec![Scope::Email]);
    assert_eq!(response.expires_in, 3600);
    assert_eq!(
        response.access_token,
        format!("signed:ClientCredId:{}:email:3600", access.id)
    );
    let refresh = response.refresh_token.unwrap();
    let sealed: Value =
        serde_json::from_str(refresh.strip_prefix("oauth-refresh-token~").unwrap()).unwrap();
    assert_eq!(sealed["client_id"], "ClientCredId");
    assert_eq!(sealed["access_token_id"], access.id.as_str());
    assert_eq!(sealed["user_id"], OWNER);
    assert_eq!(sealed["scopes"], json!(["email"]));
    let tokens = server.refresh_tokens.stored.lock().unwrap().clone();
    assert_eq!(
        tokens.first().unwrap().access_token.as_ref(),
        Some(&access.id)
    );
}

#[tokio::test]
async fn a_code_is_redeemed_once() {
    let server = server_of(vec![confidential()]);
    let code = code(&server, "ClientCredId", "").await;
    server
        .grant
        .respond(&redeem(&code, &json!({})))
        .await
        .unwrap();

    let error = error_of(server.grant.respond(&redeem(&code, &json!({}))).await);

    assert_eq!(
        error,
        OAuthError::invalid_grant("Authorization code has been revoked")
    );
    assert!(server.codes.stored.lock().unwrap().first().unwrap().revoked);
}

/// Whether every refresh token and every access token of the server is revoked.
fn everything_revoked(server: &Server) -> bool {
    let refresh = server.refresh_tokens.stored.lock().unwrap();
    let access = server.fixture.tokens.saved.lock().unwrap();
    !refresh.is_empty()
        && !access.is_empty()
        && refresh.iter().all(|token| token.revoked)
        && access.iter().all(|token| token.revoked)
}

#[tokio::test]
async fn the_refresh_token_carries_the_code_it_was_issued_from() {
    let server = server_of(vec![confidential()]);
    let code = code(&server, "ClientCredId", "").await;

    server
        .grant
        .respond(&redeem(&code, &json!({})))
        .await
        .unwrap();

    let id = server
        .codes
        .stored
        .lock()
        .unwrap()
        .first()
        .unwrap()
        .id
        .clone();
    let refresh = server.refresh_tokens.stored.lock().unwrap().clone();
    assert_eq!(refresh.first().unwrap().authorization_code, Some(id));
    assert!(!everything_revoked(&server));
}

#[tokio::test]
async fn redeeming_a_code_a_second_time_revokes_the_tokens_of_the_first() {
    let server = server_of(vec![confidential()]);
    let code = code(&server, "ClientCredId", "").await;
    server
        .grant
        .respond(&redeem(&code, &json!({})))
        .await
        .unwrap();

    let error = error_of(server.grant.respond(&redeem(&code, &json!({}))).await);

    assert_eq!(
        error,
        OAuthError::invalid_grant("Authorization code has been revoked")
    );
    assert!(everything_revoked(&server));
}

#[tokio::test]
async fn the_tokens_rotated_from_the_first_redemption_are_revoked_too() {
    let server = server_of(vec![confidential()]);
    let code = code(&server, "ClientCredId", "").await;
    server
        .grant
        .respond(&redeem(&code, &json!({})))
        .await
        .unwrap();
    let id = server
        .codes
        .stored
        .lock()
        .unwrap()
        .first()
        .unwrap()
        .id
        .clone();
    let rotated = RefreshToken::new(TokenId::parse("rotated").unwrap(), now(), None)
        .with_authorization_code(Some(id));
    server.refresh_tokens.stored.lock().unwrap().push(rotated);

    error_of(server.grant.respond(&redeem(&code, &json!({}))).await);

    let refresh = server.refresh_tokens.stored.lock().unwrap().clone();
    assert_eq!(refresh.len(), 2);
    assert!(refresh.iter().all(|token| token.revoked));
}

#[tokio::test]
async fn another_client_that_presents_the_code_revokes_nothing() {
    let server = server_of(vec![confidential(), other_client()]);
    let code = code(&server, "ClientCredId", "").await;
    server
        .grant
        .respond(&redeem(&code, &json!({})))
        .await
        .unwrap();
    let other = TokenRequest::parse(
        Some("application/json"),
        json!({
            "grant_type": "authorization_code",
            "code": code,
            "redirect_uri": "https://example.com",
        })
        .to_string()
        .as_bytes(),
        Some("Basic T3RoZXJJZDpzZWNyZXQ="),
    );

    let error = error_of(server.grant.respond(&other).await);

    assert_eq!(error.hint(), Some("Authorization code has been revoked"));
    assert!(server.credentials.replayed.lock().unwrap().is_empty());
    assert!(!everything_revoked(&server));
}

#[tokio::test]
async fn a_replay_that_cannot_revoke_is_unavailable() {
    let server = server(
        vec![confidential()],
        Arc::new(ImplicitConsent),
        Faults {
            code_revocations: true,
            ..Faults::default()
        },
    );
    let mut revoked = stored_code("revoked");
    revoked.revoked = true;
    let code = crafted(&server, &payload("revoked"), Some(revoked));

    let result = server.grant.respond(&redeem(&code, &json!({}))).await;

    assert_eq!(result, Err(TokenError::Unavailable));
}

#[tokio::test]
async fn a_redemption_that_a_replay_overtook_revokes_what_it_stored() {
    let server = server(
        vec![confidential()],
        Arc::new(ImplicitConsent),
        Faults {
            racing_replays: true,
            ..Faults::default()
        },
    );
    let code = code(&server, "ClientCredId", "").await;

    let error = error_of(server.grant.respond(&redeem(&code, &json!({}))).await);

    assert_eq!(
        error,
        OAuthError::invalid_grant("Authorization code has been revoked")
    );
    assert!(everything_revoked(&server));
}

#[tokio::test]
async fn a_replay_that_cannot_be_read_back_is_unavailable() {
    let server = server(
        vec![confidential()],
        Arc::new(ImplicitConsent),
        Faults {
            code_revocations: true,
            ..Faults::default()
        },
    );
    let code = code(&server, "ClientCredId", "").await;

    let result = server.grant.respond(&redeem(&code, &json!({}))).await;

    assert_eq!(result, Err(TokenError::Unavailable));
}

#[tokio::test]
async fn an_account_removed_while_the_code_is_redeemed_gets_the_tokens_revoked() {
    let server = server(
        vec![confidential()],
        Arc::new(ImplicitConsent),
        Faults {
            removed_owners: true,
            ..Faults::default()
        },
    );
    let code = code(&server, "ClientCredId", "").await;

    let error = error_of(server.grant.respond(&redeem(&code, &json!({}))).await);

    assert_eq!(
        error,
        OAuthError::invalid_grant("Authorization code has been revoked")
    );
    assert!(everything_revoked(&server));
}

#[tokio::test]
async fn a_code_of_no_user_asks_for_no_account() {
    let server = server(
        vec![confidential()],
        Arc::new(ImplicitConsent),
        Faults {
            owners: true,
            ..Faults::default()
        },
    );
    let mut anonymous = payload("a");
    anonymous["user_id"] = Value::Null;
    let code = crafted(&server, &anonymous, Some(stored_code("a")));

    let result = server.grant.respond(&redeem(&code, &json!({}))).await;

    assert!(result.is_ok());
}

#[tokio::test]
async fn a_code_that_another_request_claims_first_revokes_what_was_issued() {
    let server = server(
        vec![confidential()],
        Arc::new(ImplicitConsent),
        Faults {
            lost_claims: true,
            ..Faults::default()
        },
    );
    let code = crafted(&server, &payload("a"), Some(stored_code("a")));

    error_of(server.grant.respond(&redeem(&code, &json!({}))).await);

    assert_eq!(
        *server.credentials.replayed.lock().unwrap(),
        [TokenId::parse("a").unwrap()]
    );
}

#[tokio::test]
async fn a_code_that_another_request_claims_first_issues_nothing() {
    let server = server(
        vec![confidential()],
        Arc::new(ImplicitConsent),
        Faults {
            lost_claims: true,
            ..Faults::default()
        },
    );
    let code = crafted(&server, &payload("a"), Some(stored_code("a")));

    let error = error_of(server.grant.respond(&redeem(&code, &json!({}))).await);

    assert_eq!(
        error,
        OAuthError::invalid_grant("Authorization code has been revoked")
    );
    assert!(server.refresh_tokens.stored.lock().unwrap().is_empty());
    assert!(server.fixture.tokens.saved.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_public_client_redeems_with_the_verifier() {
    let server = server_of(vec![public_client()]);
    let challenge = format!("&code_challenge={CHALLENGE}&code_challenge_method=S256");
    let code = code(&server, "PublicId", &challenge).await;

    let response = server
        .grant
        .respond(&public_redeem(&code, &json!({"code_verifier": VERIFIER})))
        .await
        .unwrap();

    assert!(response.refresh_token.is_some());
}

#[tokio::test]
async fn a_wrong_verifier_is_an_invalid_grant() {
    let server = server_of(vec![public_client()]);
    let challenge = format!("&code_challenge={CHALLENGE}&code_challenge_method=S256");
    let code = code(&server, "PublicId", &challenge).await;
    let wrong = "a".repeat(64);

    let error = error_of(
        server
            .grant
            .respond(&public_redeem(&code, &json!({"code_verifier": wrong})))
            .await,
    );

    assert_eq!(
        error,
        OAuthError::invalid_grant("Failed to verify `code_verifier`.")
    );
}

#[tokio::test]
async fn a_missing_or_malformed_verifier_is_an_invalid_request() {
    let server = server_of(vec![public_client()]);
    let challenge = format!("&code_challenge={CHALLENGE}&code_challenge_method=S256");
    let code = code(&server, "PublicId", &challenge).await;

    let missing = error_of(
        server
            .grant
            .respond(&public_redeem(&code, &json!({})))
            .await,
    );
    let malformed = error_of(
        server
            .grant
            .respond(&public_redeem(&code, &json!({"code_verifier": "short"})))
            .await,
    );

    assert_eq!(missing, OAuthError::invalid_request("code_verifier"));
    assert_eq!(
        malformed,
        OAuthError::invalid_request_hint(
            "Code Verifier must follow the specifications of RFC-7636."
        )
    );
}

#[tokio::test]
async fn a_verifier_without_a_challenge_is_refused() {
    let server = server_of(vec![confidential()]);
    let code = code(&server, "ClientCredId", "").await;

    let error = error_of(
        server
            .grant
            .respond(&redeem(&code, &json!({"code_verifier": VERIFIER})))
            .await,
    );

    assert_eq!(
        error,
        OAuthError::invalid_request_hint(
            "code_verifier received when no code_challenge is present"
        )
    );
}

#[tokio::test]
async fn a_challenge_without_a_known_method_is_a_server_failure() {
    let mut payload = payload("a");
    payload["code_challenge"] = json!(CHALLENGE);
    let server = server_of(vec![confidential()]);
    let code = crafted(&server, &payload, Some(stored_code("a")));

    let result = server
        .grant
        .respond(&redeem(&code, &json!({"code_verifier": VERIFIER})))
        .await;

    assert_eq!(result, Err(TokenError::Unavailable));
}

#[tokio::test]
async fn a_request_without_a_code_is_an_invalid_request() {
    let server = server_of(vec![confidential()]);

    let error = error_of(
        server
            .grant
            .respond(&body(&json!({"grant_type": "authorization_code"})))
            .await,
    );

    assert_eq!(error, OAuthError::invalid_request("code"));
}

#[tokio::test]
async fn a_code_that_cannot_be_opened_is_an_invalid_grant() {
    let server = server_of(vec![confidential()]);

    for code in ["invalid-code", "oauth-authorization-code~not json"] {
        let error = error_of(server.grant.respond(&redeem(code, &json!({}))).await);

        assert_eq!(
            error,
            OAuthError::invalid_grant("Cannot validate the provided authorization code")
        );
    }
}

#[tokio::test]
async fn a_refresh_token_is_not_a_code() {
    let server = server_of(vec![confidential()]);

    let error = error_of(
        server
            .grant
            .respond(&redeem("oauth-refresh-token~{}", &json!({})))
            .await,
    );

    assert_eq!(error.error(), "invalid_grant");
}

#[tokio::test]
async fn a_payload_without_an_identifier_is_malformed() {
    let server = server_of(vec![confidential()]);
    let code = crafted(&server, &json!({"client_id": "ClientCredId"}), None);

    let error = error_of(server.grant.respond(&redeem(&code, &json!({}))).await);

    assert_eq!(
        error,
        OAuthError::invalid_request_hint("Authorization code malformed")
    );
}

#[tokio::test]
async fn an_expired_code_is_an_invalid_grant() {
    let server = server_of(vec![confidential()]);
    let code = code(&server, "ClientCredId", "").await;
    server.clock.advance_minutes(11);

    let error = error_of(server.grant.respond(&redeem(&code, &json!({}))).await);

    assert_eq!(
        error,
        OAuthError::invalid_grant("Authorization code has expired")
    );
}

#[tokio::test]
async fn a_code_that_is_not_stored_is_revoked() {
    let server = server_of(vec![confidential()]);
    let unknown = crafted(&server, &payload("never-stored"), None);
    let malformed = crafted(&server, &payload("not an id"), None);

    for code in [unknown, malformed] {
        let error = error_of(server.grant.respond(&redeem(&code, &json!({}))).await);

        assert_eq!(
            error,
            OAuthError::invalid_grant("Authorization code has been revoked")
        );
    }
}

#[tokio::test]
async fn a_code_that_was_revoked_is_refused() {
    let server = server_of(vec![confidential()]);
    let mut revoked = stored_code("revoked");
    revoked.revoked = true;
    let code = crafted(&server, &payload("revoked"), Some(revoked));

    let error = error_of(server.grant.respond(&redeem(&code, &json!({}))).await);

    assert_eq!(error.hint(), Some("Authorization code has been revoked"));
}

#[tokio::test]
async fn a_code_belongs_to_the_client_it_was_issued_to() {
    let server = server_of(vec![confidential(), other_client()]);
    let code = code(&server, "ClientCredId", "").await;
    let other = TokenRequest::parse(
        Some("application/json"),
        json!({"grant_type": "authorization_code", "code": code, "redirect_uri": "https://example.com"})
            .to_string()
            .as_bytes(),
        Some("Basic T3RoZXJJZDpzZWNyZXQ="),
    );

    let error = error_of(server.grant.respond(&other).await);

    assert_eq!(
        error,
        OAuthError::invalid_request_hint("Authorization code was not issued to this client")
    );
}

#[tokio::test]
async fn the_redirect_uri_must_be_the_one_of_the_authorization_request() {
    let server = server_of(vec![confidential()]);
    let code = code(&server, "ClientCredId", "").await;

    let missing = error_of(
        server
            .grant
            .respond(&body(
                &json!({"grant_type": "authorization_code", "code": code}),
            ))
            .await,
    );
    let wrong = error_of(
        server
            .grant
            .respond(&redeem(
                &code,
                &json!({"redirect_uri": "https://evil.example.com"}),
            ))
            .await,
    );

    assert_eq!(missing, OAuthError::invalid_request("redirect_uri"));
    assert_eq!(
        wrong,
        OAuthError::invalid_request_hint("Invalid redirect URI")
    );
}

#[tokio::test]
async fn a_code_without_a_redirect_uri_takes_none() {
    let server = server_of(vec![confidential()]);
    let mut without = payload("a");
    without["redirect_uri"] = Value::Null;
    let code = crafted(&server, &without, Some(stored_code("a")));

    let given = error_of(server.grant.respond(&redeem(&code, &json!({}))).await);
    let omitted = server
        .grant
        .respond(&body(
            &json!({"grant_type": "authorization_code", "code": code}),
        ))
        .await;

    assert_eq!(
        given,
        OAuthError::invalid_request_hint("Invalid redirect URI")
    );
    assert!(omitted.is_ok());
}

#[tokio::test]
async fn a_redirect_uri_that_is_no_text_is_an_invalid_request() {
    let server = server_of(vec![confidential()]);
    let code = code(&server, "ClientCredId", "").await;

    let error = error_of(
        server
            .grant
            .respond(&redeem(&code, &json!({"redirect_uri": ["a"]})))
            .await,
    );

    assert_eq!(error, OAuthError::invalid_request("redirect_uri"));
}

#[tokio::test]
async fn a_wrong_client_secret_is_an_invalid_client() {
    let server = server_of(vec![confidential()]);
    let code = code(&server, "ClientCredId", "").await;
    let wrong = TokenRequest::parse(
        Some("application/json"),
        json!({"grant_type": "authorization_code", "code": code, "redirect_uri": "https://example.com"})
            .to_string()
            .as_bytes(),
        Some("Basic Q2xpZW50Q3JlZElkOndyb25n"),
    );

    let error = error_of(server.grant.respond(&wrong).await);

    assert_eq!(error, OAuthError::invalid_client());
}

#[test]
fn the_scopes_of_a_code_are_checked_against_the_client() {
    let code = |scopes: &[&str]| CodePayload {
        scopes: scopes.iter().map(|scope| (*scope).to_owned()).collect(),
        ..serde_json::from_value(payload("a")).unwrap()
    };
    let profile_only = restricted(Grant::AuthorizationCode, Scope::Profile);

    assert_eq!(
        finalize_scopes(&code(&["email", "profile"]), &confidential()),
        Ok(vec![Scope::Email, Scope::Profile])
    );
    assert_eq!(
        finalize_scopes(&code(&["unknown"]), &confidential()),
        Err(OAuthError::invalid_scope("unknown"))
    );
    assert_eq!(
        finalize_scopes(&code(&["email"]), &profile_only),
        Err(OAuthError::invalid_scope("email"))
    );
    assert_eq!(
        finalize_scopes(&code(&["profile"]), &profile_only),
        Ok(vec![Scope::Profile])
    );
    assert_eq!(
        finalize_scopes(&code(&[]), &profile_only),
        Ok(vec![Scope::Profile])
    );
}

#[tokio::test]
async fn a_client_scope_restriction_applies_at_the_redemption() {
    let server = server_of(vec![restricted(Grant::AuthorizationCode, Scope::Profile)]);
    let code = code(&server, "ClientCredId", "").await;

    let error = error_of(server.grant.respond(&redeem(&code, &json!({}))).await);

    assert_eq!(error, OAuthError::invalid_scope("email"));
}

#[tokio::test]
async fn a_failing_port_is_unavailable() {
    let faults = [
        Faults {
            owners: true,
            ..Faults::default()
        },
        Faults {
            registry: true,
            ..Faults::default()
        },
        Faults {
            codes: true,
            ..Faults::default()
        },
        Faults {
            access_tokens: true,
            ..Faults::default()
        },
        Faults {
            signer: true,
            ..Faults::default()
        },
        Faults {
            refresh_tokens: true,
            ..Faults::default()
        },
        Faults {
            code_saves: true,
            ..Faults::default()
        },
    ];
    for faults in faults {
        let server = server(vec![confidential()], Arc::new(ImplicitConsent), faults);
        let code = crafted(&server, &payload("a"), Some(stored_code("a")));

        let result = server.grant.respond(&redeem(&code, &json!({}))).await;

        let expected = if faults.signer {
            TokenError::Signing(SigningFailed)
        } else {
            TokenError::Unavailable
        };
        assert_eq!(result, Err(expected), "{faults:?}");
    }
}

#[tokio::test]
async fn a_clock_before_the_epoch_reads_as_the_epoch() {
    let server = server_of(vec![confidential()]);
    let code = crafted(&server, &payload("a"), Some(stored_code("a")));
    let before = SystemTime::UNIX_EPOCH
        .checked_sub(Duration::from_hours(1))
        .unwrap();
    let mut ports = server_ports(&server);
    ports.clock = Arc::new(FakeClock::at(before));

    let result = AuthorizationCodeGrant::new(ports)
        .respond(&redeem(&code, &json!({})))
        .await;

    assert!(result.is_ok());
}

fn server_ports(server: &Server) -> AuthorizationCodePorts {
    server.grant.ports.clone()
}

#[tokio::test]
async fn a_code_is_still_valid_in_the_second_it_expires() {
    let server = server_of(vec![confidential()]);
    let mut at_expiry = payload("a");
    at_expiry["expire_time"] = json!(now().duration_since(UNIX_EPOCH).unwrap().as_secs());
    let code = crafted(&server, &at_expiry, Some(stored_code("a")));

    let result = server.grant.respond(&redeem(&code, &json!({}))).await;

    assert!(result.is_ok());
}

#[tokio::test]
async fn a_change_of_the_account_while_the_tokens_are_stored_revokes_them() {
    let server = server(
        vec![confidential()],
        Arc::new(ImplicitConsent),
        Faults {
            credentials_ended: true,
            ..Faults::default()
        },
    );
    let code = code(&server, "ClientCredId", "").await;

    let error = error_of(server.grant.respond(&redeem(&code, &json!({}))).await);

    assert_eq!(
        error,
        OAuthError::invalid_grant("Authorization code has been revoked")
    );
    assert!(everything_revoked(&server));
}

#[tokio::test]
async fn an_owner_check_that_fails_after_the_tokens_were_stored_revokes_them() {
    let server = server(
        vec![confidential()],
        Arc::new(ImplicitConsent),
        Faults {
            settled_owners: true,
            ..Faults::default()
        },
    );
    let code = code(&server, "ClientCredId", "").await;

    let result = server.grant.respond(&redeem(&code, &json!({}))).await;

    assert_eq!(result, Err(TokenError::Unavailable));
    assert!(
        server
            .refresh_tokens
            .stored
            .lock()
            .unwrap()
            .iter()
            .all(|token| token.revoked)
    );
    // The access token is saved again with the mark, after the save that issued it.
    let saved = server.fixture.tokens.saved.lock().unwrap();
    assert_eq!(saved.len(), 2);
    assert!(saved[1].revoked && saved[1].id == saved[0].id);
    drop(saved);
    // The pair is revoked by its own identifiers, so the code is not marked as replayed.
    assert!(server.credentials.replayed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_code_of_an_ended_state_of_the_account_is_refused_before_it_is_claimed() {
    for stale in [
        json!({"account_id": "account-0", "credentials_epoch": 0}),
        json!({"account_id": "account-1", "credentials_epoch": 7}),
    ] {
        let server = server_of(vec![confidential()]);
        let mut sealed = payload("a");
        sealed["account_id"] = stale["account_id"].clone();
        sealed["credentials_epoch"] = stale["credentials_epoch"].clone();
        let code = crafted(&server, &sealed, Some(stored_code("a")));

        let error = error_of(server.grant.respond(&redeem(&code, &json!({}))).await);

        assert_eq!(
            error,
            OAuthError::invalid_grant("Authorization code has been revoked"),
            "{stale}"
        );
        assert!(!server.codes.stored.lock().unwrap().first().unwrap().revoked);
        assert!(server.fixture.tokens.saved.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn a_code_carries_the_account_of_its_owner_to_the_exchange() {
    let server = server_of(vec![confidential()]);
    let location = server
        .endpoint
        .authorize(
            &query(
                "response_type=code&client_id=ClientCredId&redirect_uri=https%3A%2F%2Fexample.com",
            ),
            &ResourceOwner::new(OWNER.to_owned()).with_account(Account {
                id: "account-1".to_owned(),
                credentials_epoch: 0,
            }),
        )
        .await
        .unwrap();
    let code = parameter(&location, "code").unwrap();
    assert!(code.contains(r#""account_id":"account-1","credentials_epoch":0"#));

    let result = server.grant.respond(&redeem(&code, &json!({}))).await;

    assert!(result.is_ok());
}

#[tokio::test]
async fn a_code_of_an_address_without_an_account_is_refused_before_anything_is_issued() {
    let server = server(
        vec![confidential()],
        Arc::new(ImplicitConsent),
        Faults {
            absent_owners: true,
            ..Faults::default()
        },
    );
    let code = code(&server, "ClientCredId", "").await;

    let error = error_of(server.grant.respond(&redeem(&code, &json!({}))).await);

    assert_eq!(
        error,
        OAuthError::invalid_grant("Authorization code has been revoked")
    );
    assert!(server.fixture.tokens.saved.lock().unwrap().is_empty());
}
