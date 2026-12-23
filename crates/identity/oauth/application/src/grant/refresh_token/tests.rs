use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use oauth_domain::client::{Client, ClientId};
use oauth_domain::repository::{
    AccessTokenRepository, CredentialsRevoker, OAuthStoreError, RefreshTokenRepository,
};
use oauth_domain::token::{AccessToken, RefreshToken, TokenId};
use serde_json::{Value, json};
use test_support::id::SequenceUuidGenerator;

use super::*;
use crate::authorize_endpoint::owner::{Account, OwnerDirectoryUnavailable, ResourceOwner};
use crate::fakes::{FakeTokens, Fault, SETTINGS, client_id, confidential, fixture, now, public};
use crate::fakes_authorization::{
    FakeRefreshTokens, FakeSealer, REFRESH_TTL, Server, parameter, working_server,
};
use crate::token_endpoint::access_token::SigningFailed;
use crate::token_endpoint::refresh_token_issuance::RefreshTokenIssuance;

const OWNER: &str = "owner@example.com";
const AUTH: &str = "Basic Q2xpZW50Q3JlZElkOnNlY3JldA==";
const OTHER_AUTH: &str = "Basic T3RoZXJJZDpzZWNyZXQ=";

/// Access tokens that can be read back, and made to fail.
#[derive(Debug, Default)]
struct AccessStore {
    stored: Mutex<Vec<AccessToken>>,
    find_fails: bool,
    save_fails: bool,
}

#[async_trait::async_trait]
impl AccessTokenRepository for AccessStore {
    async fn find(&self, id: &TokenId) -> Result<Option<AccessToken>, OAuthStoreError> {
        if self.find_fails {
            return Err(OAuthStoreError);
        }
        Ok(self
            .stored
            .lock()
            .unwrap()
            .iter()
            .find(|token| &token.id == id)
            .cloned())
    }

    async fn save(&self, token: &AccessToken) -> Result<(), OAuthStoreError> {
        if self.save_fails {
            return Err(OAuthStoreError);
        }
        let mut stored = self.stored.lock().unwrap();
        stored.retain(|known| known.id != token.id);
        stored.push(token.clone());
        drop(stored);
        Ok(())
    }

    async fn clear_expired(&self) -> Result<u64, OAuthStoreError> {
        Ok(0)
    }
}

/// Records the families that the grant revoked, and fails when told to.
#[derive(Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one switch per answer that a test turns"
)]
struct Credentials {
    revoked: Mutex<Vec<String>>,
    failing: bool,
    /// Every read of the generation of the family answers a new number: a revocation of the
    /// family ran between two reads.
    drifting: bool,
    reads: Mutex<i64>,
    /// The codes whose tokens the grant revoked.
    codes: Mutex<Vec<TokenId>>,
    /// Every code counts as replayed: a second redemption raced the rotation.
    replayed: bool,
}

#[async_trait::async_trait]
impl CredentialsRevoker for Credentials {
    async fn revoke_for_user(&self, user_identifier: &str) -> Result<(), OAuthStoreError> {
        self.revoked
            .lock()
            .unwrap()
            .push(format!("{user_identifier} everywhere"));
        Ok(())
    }

    async fn revoke_for_client(&self, _client: &ClientId) -> Result<(), OAuthStoreError> {
        Err(OAuthStoreError)
    }

    async fn revoke_for_user_and_client(
        &self,
        user_identifier: &str,
        client: &ClientId,
    ) -> Result<(), OAuthStoreError> {
        self.revoked
            .lock()
            .unwrap()
            .push(format!("{user_identifier} at {client}"));
        if self.failing {
            return Err(OAuthStoreError);
        }
        Ok(())
    }

    async fn family_generation(
        &self,
        _user_identifier: &str,
        _client: &ClientId,
    ) -> Result<i64, OAuthStoreError> {
        if self.failing {
            return Err(OAuthStoreError);
        }
        let mut reads = self.reads.lock().unwrap();
        if self.drifting {
            *reads = reads.saturating_add(1);
        }
        Ok(*reads)
    }

    async fn revoke_for_authorization_code(&self, code: &TokenId) -> Result<(), OAuthStoreError> {
        self.codes.lock().unwrap().push(code.clone());
        Ok(())
    }

    async fn authorization_code_replayed(&self, _code: &TokenId) -> Result<bool, OAuthStoreError> {
        Ok(self.replayed)
    }
}

/// What the read that waits finds, when it differs from the plain one.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Settled {
    #[default]
    Same,
    /// A removal of the account is open: a plain read still finds it, a settled one does not.
    Removed,
    /// The credentials of the account were ended.
    CredentialsEnded,
    /// Another account holds the address.
    Replaced,
    Failing,
}

/// The accounts of the owners: only the one named is present, or the directory fails.
#[derive(Debug, Default)]
struct Directory {
    present: Option<&'static str>,
    failing: bool,
    /// How many questions are answered before the account is removed; never removed without one.
    removed_after: Option<usize>,
    asked: Mutex<usize>,
    settled: Settled,
}

fn account(id: &str, credentials_epoch: i64) -> Account {
    Account {
        id: id.to_owned(),
        credentials_epoch,
    }
}

#[async_trait::async_trait]
impl OwnerDirectory for Directory {
    async fn account(
        &self,
        identifier: &str,
    ) -> Result<Option<Account>, OwnerDirectoryUnavailable> {
        if self.failing {
            return Err(OwnerDirectoryUnavailable);
        }
        let mut asked = self.asked.lock().unwrap();
        *asked = asked.saturating_add(1);
        let removed = self.removed_after.is_some_and(|answered| *asked > answered);
        drop(asked);
        Ok((!removed && self.present == Some(identifier)).then(|| account("account-1", 0)))
    }

    async fn settled_account(
        &self,
        identifier: &str,
    ) -> Result<Option<Account>, OwnerDirectoryUnavailable> {
        let found = self.account(identifier).await?;
        match self.settled {
            Settled::Same => Ok(found),
            Settled::Removed => Ok(None),
            Settled::CredentialsEnded => Ok(found.map(|_| account("account-1", 1))),
            Settled::Replaced => Ok(found.map(|_| account("account-2", 0))),
            Settled::Failing => Err(OwnerDirectoryUnavailable),
        }
    }
}

/// How the refresh-token store answers `revoke`.
#[derive(Debug, Clone, Copy)]
enum Revoke {
    Delegate,
    Lose,
    Fail,
}

/// Refresh tokens over the fake of the authorization tests, with the answers a test turns.
#[derive(Debug)]
struct Refresh {
    inner: Arc<FakeRefreshTokens>,
    find_fails: bool,
    revoke: Revoke,
}

#[async_trait::async_trait]
impl RefreshTokenRepository for Refresh {
    async fn find(&self, id: &TokenId) -> Result<Option<RefreshToken>, OAuthStoreError> {
        if self.find_fails {
            return Err(OAuthStoreError);
        }
        self.inner.find(id).await
    }

    async fn save(&self, token: &RefreshToken) -> Result<(), OAuthStoreError> {
        self.inner.save(token).await
    }

    async fn revoke(&self, id: &TokenId) -> Result<bool, OAuthStoreError> {
        match self.revoke {
            Revoke::Delegate => self.inner.revoke(id).await,
            Revoke::Lose => Ok(false),
            Revoke::Fail => Err(OAuthStoreError),
        }
    }

    async fn clear_expired(&self) -> Result<u64, OAuthStoreError> {
        self.inner.clear_expired().await
    }
}

/// The port or the step that fails in a test.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Break {
    #[default]
    Nothing,
    RefreshFind,
    RefreshRevoke,
    /// Another request revoked the refresh token between the read and the revocation.
    RefreshRevokeLost,
    RefreshSave,
    AccessFind,
    AccessSave,
    Signer,
    /// The revocation of a family fails.
    Credentials,
    /// A revocation of the family runs while the new tokens are stored.
    FamilyRevokedMeanwhile,
    /// A second redemption of the authorization code runs while the new tokens are stored.
    CodeReplayedMeanwhile,
}

/// What a test changes about the working setup.
#[derive(Debug, Default)]
struct Setup {
    /// The clients the grant knows, when they differ from the ones of the authorization.
    grant_clients: Option<Vec<Client>>,
    /// The `scope` of the authorization request.
    scope: &'static str,
    broken: Break,
    /// The directory of the owners, when it is not the one that knows `OWNER`.
    directory: Option<Directory>,
}

struct Rig {
    server: Server,
    grant: RefreshTokenGrant,
    access: Arc<AccessStore>,
    /// The families that the grant revoked.
    credentials: Arc<Credentials>,
    /// The access tokens that the grant issued.
    issued: Arc<FakeTokens>,
    /// The refresh token that the authorization code was traded for.
    refresh_token: String,
}

fn other_client() -> Client {
    let mut other = confidential();
    other.id = client_id("OtherId");
    other
}

fn query(text: &str) -> TokenRequest {
    TokenRequest::parse(None, text.as_bytes(), None)
}

async fn rig(clients: Vec<Client>, setup: Setup) -> Rig {
    let server = working_server(clients);
    let scope = if setup.scope.is_empty() {
        String::new()
    } else {
        format!("&scope={}", setup.scope)
    };
    let location = server
        .endpoint
        .authorize(
            &query(&format!(
                "response_type=code&client_id=ClientCredId&redirect_uri=https%3A%2F%2Fexample.com{scope}"
            )),
            &ResourceOwner::new(OWNER.to_owned()),
        )
        .await
        .unwrap();
    let code = parameter(&location, "code").unwrap();
    let redeemed = server
        .grant
        .respond(&TokenRequest::parse(
            Some("application/json"),
            json!({
                "grant_type": "authorization_code",
                "code": code,
                "redirect_uri": "https://example.com",
            })
            .to_string()
            .as_bytes(),
            Some(AUTH),
        ))
        .await
        .unwrap();
    let access = Arc::new(AccessStore {
        stored: Mutex::new(server.fixture.tokens.saved.lock().unwrap().clone()),
        find_fails: setup.broken == Break::AccessFind,
        save_fails: setup.broken == Break::AccessSave,
    });
    let refresh_store = Arc::new(FakeRefreshTokens {
        stored: Mutex::new(server.refresh_tokens.stored.lock().unwrap().clone()),
        failing: setup.broken == Break::RefreshSave,
    });
    let clients = setup
        .grant_clients
        .unwrap_or_else(|| vec![confidential(), other_client(), public()]);
    let fault = if setup.broken == Break::Signer {
        Fault::Signer
    } else {
        Fault::None
    };
    let grant_fixture = fixture(clients, fault, SETTINGS);
    let sealer: Arc<dyn PayloadSealer> = Arc::new(FakeSealer::default());
    let store = Arc::new(Refresh {
        inner: Arc::<FakeRefreshTokens>::clone(&refresh_store),
        find_fails: setup.broken == Break::RefreshFind,
        revoke: match setup.broken {
            Break::RefreshRevoke => Revoke::Fail,
            Break::RefreshRevokeLost => Revoke::Lose,
            Break::Nothing
            | Break::RefreshFind
            | Break::RefreshSave
            | Break::AccessFind
            | Break::AccessSave
            | Break::Signer
            | Break::Credentials
            | Break::FamilyRevokedMeanwhile
            | Break::CodeReplayedMeanwhile => Revoke::Delegate,
        },
    });
    let credentials = Arc::new(Credentials {
        revoked: Mutex::default(),
        failing: setup.broken == Break::Credentials,
        drifting: setup.broken == Break::FamilyRevokedMeanwhile,
        reads: Mutex::default(),
        codes: Mutex::default(),
        replayed: setup.broken == Break::CodeReplayedMeanwhile,
    });
    let grant = RefreshTokenGrant::new(RefreshTokenPorts {
        clients: Arc::clone(&grant_fixture.authenticator),
        sealer: Arc::clone(&sealer),
        refresh_tokens: Arc::<Refresh>::clone(&store),
        access_token_store: Arc::<AccessStore>::clone(&access),
        owners: Arc::new(setup.directory.unwrap_or_else(|| Directory {
            present: Some(OWNER),
            ..Directory::default()
        })),
        credentials: Arc::<Credentials>::clone(&credentials),
        access_tokens: Arc::clone(&grant_fixture.issuance),
        issuance: Arc::new(RefreshTokenIssuance::new(
            store,
            sealer,
            Arc::<test_support::clock::FakeClock>::clone(&server.clock),
            Arc::new(SequenceUuidGenerator::starting_at(1000)),
            REFRESH_TTL,
        )),
        clock: Arc::<test_support::clock::FakeClock>::clone(&server.clock),
    });
    Rig {
        refresh_token: redeemed.refresh_token.unwrap(),
        server: Server {
            refresh_tokens: refresh_store,
            ..server
        },
        grant,
        access,
        credentials,
        issued: Arc::clone(&grant_fixture.tokens),
    }
}

async fn working_rig() -> Rig {
    rig(vec![confidential()], Setup::default()).await
}

fn request(token: &str, auth: Option<&str>, extra: &Value) -> TokenRequest {
    let mut fields = json!({"grant_type": "refresh_token", "refresh_token": token});
    if let (Some(fields), Some(extra)) = (fields.as_object_mut(), extra.as_object()) {
        fields.extend(extra.clone());
    }
    TokenRequest::parse(
        Some("application/json"),
        fields.to_string().as_bytes(),
        auth,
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

fn payload(client: &str, id: &str, scopes: &[&str]) -> Value {
    json!({
        "client_id": client,
        "refresh_token_id": id,
        "access_token_id": "access-of-crafted",
        "scopes": scopes,
        "user_id": OWNER,
        "expire_time": now().duration_since(UNIX_EPOCH).unwrap().as_secs().saturating_add(3600),
    })
}

/// A sealed refresh token with `payload`, and the record of it when `stored`.
fn crafted(rig: &Rig, payload: &Value, stored: Option<&str>) -> String {
    if let Some(id) = stored {
        rig.server
            .refresh_tokens
            .stored
            .lock()
            .unwrap()
            .push(RefreshToken::new(
                TokenId::parse(id).unwrap(),
                now().checked_add(Duration::from_hours(1)).unwrap(),
                None,
            ));
    }
    format!("oauth-refresh-token~{payload}")
}

fn tail(rig: &Rig) -> RefreshToken {
    rig.server
        .refresh_tokens
        .stored
        .lock()
        .unwrap()
        .last()
        .cloned()
        .unwrap()
}

#[tokio::test]
async fn it_serves_the_refresh_token_grant() {
    let rig = working_rig().await;

    assert_eq!(rig.grant.grant(), Grant::RefreshToken);
}

#[tokio::test]
async fn a_refresh_token_is_traded_for_a_new_pair_and_rotated() {
    let rig = working_rig().await;

    let response = rig
        .grant
        .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
        .await
        .unwrap();

    let new_refresh = response.refresh_token.unwrap();
    assert_ne!(new_refresh, rig.refresh_token);
    assert_eq!(response.expires_in, 3600);
    let sealed: Value =
        serde_json::from_str(new_refresh.strip_prefix("oauth-refresh-token~").unwrap()).unwrap();
    assert_eq!(sealed["client_id"], "ClientCredId");
    assert_eq!(sealed["user_id"], OWNER);
    assert_eq!(sealed["scopes"], json!(["email"]));
    let tokens = rig.server.refresh_tokens.stored.lock().unwrap().clone();
    assert_eq!(tokens.len(), 2);
    assert!(tokens.first().unwrap().revoked);
    let new = tokens.last().unwrap();
    assert!(!new.revoked);
    assert_eq!(new.id.as_str(), sealed["refresh_token_id"]);
    assert_eq!(
        new.access_token.as_ref().unwrap().as_str(),
        sealed["access_token_id"]
    );
    let old_access = rig.access.stored.lock().unwrap().clone();
    assert_eq!(old_access.len(), 1);
    assert!(old_access.first().unwrap().revoked);
    let issued = rig.issued.saved.lock().unwrap().clone();
    assert_eq!(issued.len(), 1);
    let issued = issued.first().unwrap();
    assert_eq!(issued.user_identifier.as_deref(), Some(OWNER));
    assert_eq!(issued.scopes, vec![Scope::Email]);
    assert_eq!(new.access_token.as_ref(), Some(&issued.id));
}

#[tokio::test]
async fn the_new_access_token_acts_for_the_user_of_the_old_one() {
    let rig = working_rig().await;

    let response = rig
        .grant
        .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
        .await
        .unwrap();

    assert!(response.access_token.starts_with("signed:ClientCredId:"));
    assert!(response.access_token.ends_with(":email:3600"));
}

#[tokio::test]
async fn a_refresh_token_is_used_once() {
    let rig = working_rig().await;
    rig.grant
        .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
        .await
        .unwrap();

    let error = error_of(
        rig.grant
            .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
            .await,
    );

    assert_eq!(
        error,
        OAuthError::invalid_refresh_token("Token has been revoked")
    );
    assert_eq!(error.status(), 400);
    assert_eq!(error.error(), "invalid_grant");
    assert_eq!(error.message(), "The refresh token is invalid.");
}

#[tokio::test]
async fn the_token_of_a_request_that_loses_the_race_is_refused() {
    let rig = rig(
        vec![confidential()],
        Setup {
            broken: Break::RefreshRevokeLost,
            ..Setup::default()
        },
    )
    .await;

    let error = error_of(
        rig.grant
            .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
            .await,
    );

    assert_eq!(
        error,
        OAuthError::invalid_refresh_token("Token has been revoked")
    );
    assert!(rig.issued.saved.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_request_without_a_refresh_token_is_invalid() {
    let rig = working_rig().await;

    let error = error_of(
        rig.grant
            .respond(&TokenRequest::parse(
                Some("application/json"),
                json!({"grant_type": "refresh_token"})
                    .to_string()
                    .as_bytes(),
                Some(AUTH),
            ))
            .await,
    );

    assert_eq!(error, OAuthError::invalid_request("refresh_token"));
}

#[tokio::test]
async fn text_that_is_no_refresh_token_cannot_be_decrypted() {
    let rig = working_rig().await;
    let wrong_shape = crafted(&rig, &json!({"client_id": "ClientCredId"}), None);

    for token in [
        "invalid-refresh-token",
        "oauth-refresh-token~not json",
        &wrong_shape,
    ] {
        let error = error_of(
            rig.grant
                .respond(&request(token, Some(AUTH), &json!({})))
                .await,
        );

        assert_eq!(
            error,
            OAuthError::invalid_refresh_token("Cannot decrypt the refresh token")
        );
    }
}

#[tokio::test]
async fn an_authorization_code_is_not_a_refresh_token() {
    let rig = working_rig().await;

    let error = error_of(
        rig.grant
            .respond(&request(
                "oauth-authorization-code~{}",
                Some(AUTH),
                &json!({}),
            ))
            .await,
    );

    assert_eq!(
        error,
        OAuthError::invalid_refresh_token("Cannot decrypt the refresh token")
    );
}

#[tokio::test]
async fn a_token_of_another_client_is_refused() {
    let rig = working_rig().await;

    let error = error_of(
        rig.grant
            .respond(&request(&rig.refresh_token, Some(OTHER_AUTH), &json!({})))
            .await,
    );

    assert_eq!(
        error,
        OAuthError::invalid_refresh_token("Token is not linked to client")
    );
}

#[tokio::test]
async fn an_expired_token_is_refused() {
    let rig = working_rig().await;
    rig.server
        .clock
        .advance(REFRESH_TTL + Duration::from_secs(1));

    let error = error_of(
        rig.grant
            .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
            .await,
    );

    assert_eq!(
        error,
        OAuthError::invalid_refresh_token("Token has expired")
    );
}

#[tokio::test]
async fn a_token_is_good_until_its_last_second() {
    let rig = working_rig().await;
    rig.server.clock.advance(REFRESH_TTL);

    let response = rig
        .grant
        .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
        .await;

    assert!(response.is_ok());
}

#[tokio::test]
async fn a_revoked_token_is_refused() {
    let rig = working_rig().await;
    rig.server.refresh_tokens.stored.lock().unwrap()[0].revoked = true;

    let error = error_of(
        rig.grant
            .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
            .await,
    );

    assert_eq!(
        error,
        OAuthError::invalid_refresh_token("Token has been revoked")
    );
}

#[tokio::test]
async fn a_token_that_is_not_stored_counts_as_revoked() {
    let rig = working_rig().await;
    rig.server.refresh_tokens.stored.lock().unwrap().clear();

    let error = error_of(
        rig.grant
            .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
            .await,
    );

    assert_eq!(
        error,
        OAuthError::invalid_refresh_token("Token has been revoked")
    );
}

#[tokio::test]
async fn a_token_with_a_malformed_identifier_counts_as_revoked() {
    let rig = working_rig().await;
    let token = crafted(
        &rig,
        &payload("ClientCredId", "not an id", &["email"]),
        None,
    );

    let error = error_of(
        rig.grant
            .respond(&request(&token, Some(AUTH), &json!({})))
            .await,
    );

    assert_eq!(
        error,
        OAuthError::invalid_refresh_token("Token has been revoked")
    );
}

#[tokio::test]
async fn a_token_whose_access_token_is_gone_is_still_redeemed() {
    let rig = working_rig().await;
    let mut crafted_payload = payload("ClientCredId", "crafted", &["email"]);
    crafted_payload["access_token_id"] = json!("not an id");
    let token = crafted(&rig, &crafted_payload, Some("crafted"));

    let response = rig
        .grant
        .respond(&request(&token, Some(AUTH), &json!({})))
        .await
        .unwrap();

    assert!(response.refresh_token.is_some());
    assert!(!rig.access.stored.lock().unwrap().first().unwrap().revoked);
}

#[tokio::test]
async fn an_access_token_that_is_not_stored_needs_no_revocation() {
    let rig = working_rig().await;
    let token = crafted(
        &rig,
        &payload("ClientCredId", "crafted", &["email"]),
        Some("crafted"),
    );

    let response = rig
        .grant
        .respond(&request(&token, Some(AUTH), &json!({})))
        .await
        .unwrap();

    assert!(response.refresh_token.is_some());
    assert!(!rig.access.stored.lock().unwrap().first().unwrap().revoked);
}

#[tokio::test]
async fn a_request_may_ask_for_fewer_scopes() {
    let rig = rig(
        vec![confidential()],
        Setup {
            scope: "email%20profile",
            ..Setup::default()
        },
    )
    .await;

    let response = rig
        .grant
        .respond(&request(
            &rig.refresh_token,
            Some(AUTH),
            &json!({"scope": "profile"}),
        ))
        .await
        .unwrap();

    assert!(response.access_token.contains(":profile:"));
    let sealed: Value = serde_json::from_str(
        response
            .refresh_token
            .unwrap()
            .strip_prefix("oauth-refresh-token~")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(sealed["scopes"], json!(["profile"]));
}

#[tokio::test]
async fn a_request_without_scopes_keeps_the_old_ones() {
    let rig = rig(
        vec![confidential()],
        Setup {
            scope: "email%20profile",
            ..Setup::default()
        },
    )
    .await;

    for (id, blank) in [
        ("crafted1", json!({})),
        ("crafted2", json!({"scope": "  "})),
    ] {
        let token = crafted(
            &rig,
            &payload("ClientCredId", id, &["email", "profile"]),
            Some(id),
        );
        let response = rig
            .grant
            .respond(&request(&token, Some(AUTH), &blank))
            .await
            .unwrap();

        assert!(response.access_token.contains(":email,profile:"));
    }
}

#[tokio::test]
async fn a_request_may_not_ask_for_more_scopes() {
    let rig = working_rig().await;

    let error = error_of(
        rig.grant
            .respond(&request(
                &rig.refresh_token,
                Some(AUTH),
                &json!({"scope": "email profile"}),
            ))
            .await,
    );

    assert_eq!(error, OAuthError::invalid_scope("profile"));
    assert!(!rig.server.refresh_tokens.stored.lock().unwrap()[0].revoked);
}

#[tokio::test]
async fn an_unknown_scope_is_refused() {
    let rig = working_rig().await;

    let error = error_of(
        rig.grant
            .respond(&request(
                &rig.refresh_token,
                Some(AUTH),
                &json!({"scope": "bogus"}),
            ))
            .await,
    );

    assert_eq!(error, OAuthError::invalid_scope("bogus"));
}

#[tokio::test]
async fn a_scope_that_is_no_text_is_an_invalid_request() {
    let rig = working_rig().await;

    let error = error_of(
        rig.grant
            .respond(&request(
                &rig.refresh_token,
                Some(AUTH),
                &json!({"scope": ["email"]}),
            ))
            .await,
    );

    assert_eq!(error, OAuthError::invalid_request("scope"));
}

#[tokio::test]
async fn a_client_that_lost_a_scope_cannot_refresh_it() {
    let narrowed = confidential().with_scopes(vec![Scope::Email]);
    let rig = rig(
        vec![confidential()],
        Setup {
            scope: "email%20profile",
            grant_clients: Some(vec![narrowed]),
            ..Setup::default()
        },
    )
    .await;

    let error = error_of(
        rig.grant
            .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
            .await,
    );

    assert_eq!(error, OAuthError::invalid_scope("profile"));
}

#[tokio::test]
async fn a_token_without_scopes_gets_the_scopes_of_the_client() {
    let limited = confidential().with_scopes(vec![Scope::Profile]);
    let rig = rig(
        vec![confidential()],
        Setup {
            grant_clients: Some(vec![limited]),
            ..Setup::default()
        },
    )
    .await;
    let token = crafted(
        &rig,
        &payload("ClientCredId", "crafted", &[]),
        Some("crafted"),
    );

    let response = rig
        .grant
        .respond(&request(&token, Some(AUTH), &json!({})))
        .await
        .unwrap();

    assert!(response.access_token.contains(":profile:"));
}

#[tokio::test]
async fn a_public_client_refreshes_with_its_id() {
    let rig = rig(
        vec![confidential()],
        Setup {
            grant_clients: Some(vec![public()]),
            ..Setup::default()
        },
    )
    .await;
    let token = crafted(
        &rig,
        &payload("PublicId", "crafted", &["email"]),
        Some("crafted"),
    );

    let response = rig
        .grant
        .respond(&request(&token, None, &json!({"client_id": "PublicId"})))
        .await
        .unwrap();

    assert!(response.refresh_token.is_some());
    assert!(tail(&rig).access_token.is_some());
}

#[tokio::test]
async fn a_client_that_fails_to_authenticate_is_refused() {
    let rig = working_rig().await;

    let error = error_of(
        rig.grant
            .respond(&request(
                &rig.refresh_token,
                Some("Basic Q2xpZW50Q3JlZElkOndyb25n"),
                &json!({}),
            ))
            .await,
    );

    assert_eq!(error, OAuthError::invalid_client());
}

#[tokio::test]
async fn a_failing_store_is_unavailable() {
    let breaks = [
        Break::RefreshFind,
        Break::RefreshRevoke,
        Break::AccessFind,
        Break::AccessSave,
        Break::RefreshSave,
        Break::Signer,
    ];

    for broken in breaks {
        let rig = rig(
            vec![confidential()],
            Setup {
                broken,
                ..Setup::default()
            },
        )
        .await;

        let result = rig
            .grant
            .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
            .await;

        let expected = if matches!(broken, Break::Signer) {
            TokenError::Signing(SigningFailed)
        } else {
            TokenError::Unavailable
        };
        assert_eq!(result.err(), Some(expected));
    }
}

fn families(rig: &Rig) -> Vec<String> {
    rig.credentials.revoked.lock().unwrap().clone()
}

#[tokio::test]
async fn presenting_a_rotated_refresh_token_again_revokes_the_credentials_of_the_user_at_the_client()
 {
    let rig = working_rig().await;
    rig.grant
        .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
        .await
        .unwrap();
    assert_eq!(families(&rig), Vec::<String>::new());

    let error = error_of(
        rig.grant
            .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
            .await,
    );

    assert_eq!(
        error,
        OAuthError::invalid_refresh_token("Token has been revoked")
    );
    assert_eq!(families(&rig), [format!("{OWNER} at ClientCredId")]);
}

#[tokio::test]
async fn a_reuse_revokes_the_family_even_when_the_directory_fails() {
    let rig = rig(
        vec![confidential()],
        Setup {
            directory: Some(Directory {
                failing: true,
                ..Directory::default()
            }),
            ..Setup::default()
        },
    )
    .await;
    rig.server.refresh_tokens.stored.lock().unwrap()[0].revoked = true;

    let result = rig
        .grant
        .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
        .await;

    assert!(result.is_err());
    assert_eq!(families(&rig), [format!("{OWNER} at ClientCredId")]);
}

#[tokio::test]
async fn a_request_that_loses_the_race_for_a_refresh_token_revokes_the_family_too() {
    let rig = rig(
        vec![confidential()],
        Setup {
            broken: Break::RefreshRevokeLost,
            ..Setup::default()
        },
    )
    .await;

    let result = rig
        .grant
        .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
        .await;

    assert!(result.is_err());
    assert_eq!(families(&rig), [format!("{OWNER} at ClientCredId")]);
}

#[tokio::test]
async fn a_refresh_token_that_is_unknown_forged_expired_or_unattributed_revokes_nothing() {
    let rig = working_rig().await;
    let unknown = crafted(
        &rig,
        &payload("ClientCredId", "never-stored", &["email"]),
        None,
    );
    let malformed = crafted(
        &rig,
        &payload("ClientCredId", "not an id", &["email"]),
        None,
    );
    let mut expired_payload = payload("ClientCredId", "expired", &["email"]);
    expired_payload["expire_time"] = json!(1);
    let expired = crafted(&rig, &expired_payload, Some("expired"));
    let mut anonymous_payload = payload("ClientCredId", "anonymous", &["email"]);
    anonymous_payload["user_id"] = Value::Null;
    let anonymous = crafted(&rig, &anonymous_payload, Some("anonymous"));
    rig.server
        .refresh_tokens
        .stored
        .lock()
        .unwrap()
        .last_mut()
        .unwrap()
        .revoked = true;
    let forged = "oauth-refresh-token~not json".to_owned();
    let other_client = rig.refresh_token.clone();

    for token in [unknown, malformed, expired, anonymous, forged] {
        let result = rig
            .grant
            .respond(&request(&token, Some(AUTH), &json!({})))
            .await;
        assert!(result.is_err());
    }
    let result = rig
        .grant
        .respond(&request(&other_client, Some(OTHER_AUTH), &json!({})))
        .await;

    assert!(result.is_err());
    assert_eq!(families(&rig), Vec::<String>::new());
}

#[tokio::test]
async fn a_family_that_cannot_be_revoked_makes_the_reuse_unavailable() {
    let rig = rig(
        vec![confidential()],
        Setup {
            broken: Break::Credentials,
            ..Setup::default()
        },
    )
    .await;
    rig.server.refresh_tokens.stored.lock().unwrap()[0].revoked = true;

    let result = rig
        .grant
        .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
        .await;

    assert_eq!(result.err(), Some(TokenError::Unavailable));
}

#[tokio::test]
async fn a_token_whose_owner_changed_the_address_or_is_gone_is_refused_and_its_family_revoked() {
    for present in [None, Some("renamed@example.com")] {
        let rig = rig(
            vec![confidential()],
            Setup {
                directory: Some(Directory {
                    present,
                    ..Directory::default()
                }),
                ..Setup::default()
            },
        )
        .await;

        let error = error_of(
            rig.grant
                .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
                .await,
        );

        assert_eq!(error.error(), "invalid_grant");
        // No generation is written for an address without an account.
        assert_eq!(families(&rig), [format!("{OWNER} everywhere")]);
        assert!(tail(&rig).revoked);
        assert!(rig.issued.saved.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn an_account_removed_while_the_new_tokens_are_stored_gets_them_revoked() {
    let rig = rig(
        vec![confidential()],
        Setup {
            directory: Some(Directory {
                present: Some(OWNER),
                removed_after: Some(1),
                ..Directory::default()
            }),
            ..Setup::default()
        },
    )
    .await;

    let error = error_of(
        rig.grant
            .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
            .await,
    );

    assert_eq!(error.error(), "invalid_grant");
    assert_eq!(rig.issued.saved.lock().unwrap().len(), 1);
    assert_eq!(families(&rig), [format!("{OWNER} everywhere")]);
}

#[tokio::test]
async fn an_account_whose_removal_is_still_open_gets_the_new_tokens_revoked() {
    let rig = rig(
        vec![confidential()],
        Setup {
            directory: Some(Directory {
                present: Some(OWNER),
                settled: Settled::Removed,
                ..Directory::default()
            }),
            ..Setup::default()
        },
    )
    .await;

    let error = error_of(
        rig.grant
            .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
            .await,
    );

    assert_eq!(error.error(), "invalid_grant");
    assert_eq!(rig.issued.saved.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_directory_that_fails_makes_the_refresh_unavailable() {
    let rig = rig(
        vec![confidential()],
        Setup {
            directory: Some(Directory {
                failing: true,
                ..Directory::default()
            }),
            ..Setup::default()
        },
    )
    .await;

    let result = rig
        .grant
        .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
        .await;

    assert_eq!(result.err(), Some(TokenError::Unavailable));
    assert_eq!(families(&rig), Vec::<String>::new());
}

#[tokio::test]
async fn a_token_without_a_user_needs_no_owner() {
    let rig = rig(
        vec![confidential()],
        Setup {
            directory: Some(Directory {
                failing: true,
                ..Directory::default()
            }),
            ..Setup::default()
        },
    )
    .await;
    let mut anonymous = payload("ClientCredId", "anonymous", &["email"]);
    anonymous["user_id"] = Value::Null;
    let token = crafted(&rig, &anonymous, Some("anonymous"));

    let result = rig
        .grant
        .respond(&request(&token, Some(AUTH), &json!({})))
        .await;

    assert!(result.is_ok());
}

#[tokio::test]
async fn a_family_revoked_while_the_new_tokens_are_stored_revokes_them_too() {
    let rig = rig(
        vec![confidential()],
        Setup {
            broken: Break::FamilyRevokedMeanwhile,
            ..Setup::default()
        },
    )
    .await;

    let error = error_of(
        rig.grant
            .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
            .await,
    );

    assert_eq!(
        error,
        OAuthError::invalid_refresh_token("Token has been revoked")
    );
    assert_eq!(families(&rig), [format!("{OWNER} at ClientCredId")]);
}

#[tokio::test]
async fn the_rotated_token_descends_from_the_code_of_the_old_one() {
    let rig = rig(vec![confidential()], Setup::default()).await;
    let first = tail(&rig);
    let code = first.authorization_code.clone().unwrap();

    rig.grant
        .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
        .await
        .unwrap();

    assert_eq!(tail(&rig).authorization_code, Some(code));
}

#[tokio::test]
async fn a_code_replayed_while_the_tokens_rotate_revokes_them_and_refuses_the_request() {
    let rig = rig(
        vec![confidential()],
        Setup {
            broken: Break::CodeReplayedMeanwhile,
            ..Setup::default()
        },
    )
    .await;
    let code = tail(&rig).authorization_code.unwrap();

    let error = error_of(
        rig.grant
            .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
            .await,
    );

    assert_eq!(
        error,
        OAuthError::invalid_refresh_token("Token has been revoked")
    );
    assert_eq!(*rig.credentials.codes.lock().unwrap(), [code]);
}

#[tokio::test]
async fn a_generation_that_cannot_be_read_makes_the_refresh_unavailable() {
    let rig = rig(
        vec![confidential()],
        Setup {
            broken: Break::Credentials,
            ..Setup::default()
        },
    )
    .await;

    let result = rig
        .grant
        .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
        .await;

    assert_eq!(result.err(), Some(TokenError::Unavailable));
    assert!(rig.issued.saved.lock().unwrap().is_empty());
}

/// The refresh of the working rig over an owner that reads as `settled` once the pair is stored.
async fn refresh_settling_as(settled: Settled) -> (Rig, Result<TokenResponse, TokenError>) {
    let rig = rig(
        vec![confidential()],
        Setup {
            directory: Some(Directory {
                present: Some(OWNER),
                settled,
                ..Directory::default()
            }),
            ..Setup::default()
        },
    )
    .await;
    let result = rig
        .grant
        .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
        .await;
    (rig, result)
}

/// Whether the pair that the refresh stored is revoked.
fn stored_pair_revoked(rig: &Rig) -> bool {
    let issued = rig.issued.saved.lock().unwrap().first().unwrap().id.clone();
    let access = rig.access.stored.lock().unwrap();
    tail(rig).revoked
        && access
            .iter()
            .all(|token| token.id != issued || token.revoked)
}

#[tokio::test]
async fn a_change_while_the_pair_is_stored_revokes_that_pair_only() {
    for (settled, message) in [
        (Settled::CredentialsEnded, "Token has been revoked"),
        (
            Settled::Replaced,
            "The resource owner of the token no longer exists",
        ),
    ] {
        let (rig, result) = refresh_settling_as(settled).await;

        assert_eq!(
            error_of(result),
            OAuthError::invalid_refresh_token(message),
            "{settled:?}"
        );
        assert!(stored_pair_revoked(&rig), "{settled:?}");
        assert_eq!(families(&rig), Vec::<String>::new(), "{settled:?}");
    }
}

#[tokio::test]
async fn an_owner_check_that_fails_after_the_pair_was_stored_revokes_it() {
    let (rig, result) = refresh_settling_as(Settled::Failing).await;

    assert_eq!(result.err(), Some(TokenError::Unavailable));
    assert!(stored_pair_revoked(&rig));
}

#[tokio::test]
async fn a_token_of_an_account_that_no_longer_holds_the_address_revokes_only_itself() {
    let rig = working_rig().await;
    let mut other = payload("ClientCredId", "other", &["email"]);
    other["account_id"] = json!("account-0");
    let token = crafted(&rig, &other, Some("other"));

    let error = error_of(
        rig.grant
            .respond(&request(&token, Some(AUTH), &json!({})))
            .await,
    );

    assert_eq!(
        error,
        OAuthError::invalid_refresh_token("The resource owner of the token no longer exists")
    );
    assert!(tail(&rig).revoked);
    assert!(rig.issued.saved.lock().unwrap().is_empty());

    // Presented again, it is a reuse that has nothing of the new holder to revoke.
    error_of(
        rig.grant
            .respond(&request(&token, Some(AUTH), &json!({})))
            .await,
    );
    assert_eq!(families(&rig), Vec::<String>::new());
}

#[tokio::test]
async fn a_gone_owner_whose_token_cannot_be_revoked_is_unavailable() {
    let rig = rig(
        vec![confidential()],
        Setup {
            broken: Break::RefreshRevoke,
            directory: Some(Directory::default()),
            ..Setup::default()
        },
    )
    .await;

    let result = rig
        .grant
        .respond(&request(&rig.refresh_token, Some(AUTH), &json!({})))
        .await;

    assert_eq!(result.err(), Some(TokenError::Unavailable));
}
