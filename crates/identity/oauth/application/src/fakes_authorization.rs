//! In-memory ports and builders for the tests of the authorization endpoint and of the
//! `authorization_code` grant.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use oauth_domain::client::{Client, ClientId};
use oauth_domain::code::AuthorizationCode;
use oauth_domain::pkce::ChallengeDigest;
use oauth_domain::repository::{
    AuthorizationCodeRepository, CredentialsRevoker, OAuthStoreError, RefreshTokenRepository,
};
use oauth_domain::token::{RefreshToken, TokenId};
use shared_application::rate_limit::text::form_pairs;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;

use crate::authorize_endpoint::consent::{AuthorizationConsent, ImplicitConsent};
use crate::authorize_endpoint::owner::{Account, OwnerDirectory, OwnerDirectoryUnavailable};
use crate::authorize_endpoint::{AuthorizeEndpoint, AuthorizePorts};
use crate::fakes::{FakeClients, FakeTokens, Fault, Fixture, SETTINGS, fixture, now};
use crate::grant::authorization_code::{AuthorizationCodeGrant, AuthorizationCodePorts};
use crate::token_endpoint::refresh_token_issuance::RefreshTokenIssuance;
use crate::token_endpoint::sealer::{OpenFailed, PayloadSealer, Purpose, SealFailed};

/// Seals a payload by writing the purpose before it, so that a test can read what was sealed.
#[derive(Debug, Default)]
pub(crate) struct FakeSealer {
    pub(crate) failing: bool,
}

impl PayloadSealer for FakeSealer {
    fn seal(&self, purpose: Purpose, payload: &str) -> Result<String, SealFailed> {
        if self.failing {
            return Err(SealFailed);
        }
        Ok(format!("{}~{payload}", purpose.label()))
    }

    fn open(&self, purpose: Purpose, sealed: &str) -> Result<String, OpenFailed> {
        sealed
            .strip_prefix(&format!("{}~", purpose.label()))
            .map(str::to_owned)
            .ok_or(OpenFailed)
    }
}

/// Authorization codes in a list, which can be made to fail.
#[derive(Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one switch per operation that a test makes fail"
)]
pub(crate) struct FakeCodes {
    pub(crate) stored: Mutex<Vec<AuthorizationCode>>,
    pub(crate) failing_finds: bool,
    pub(crate) failing_saves: bool,
    /// Another request claims the code first: `revoke` answers that this call did not win.
    pub(crate) lost_claims: bool,
}

#[async_trait::async_trait]
impl AuthorizationCodeRepository for FakeCodes {
    async fn find(&self, id: &TokenId) -> Result<Option<AuthorizationCode>, OAuthStoreError> {
        if self.failing_finds {
            return Err(OAuthStoreError);
        }
        Ok(self
            .stored
            .lock()
            .unwrap()
            .iter()
            .find(|code| &code.id == id)
            .cloned())
    }

    async fn save(&self, code: &AuthorizationCode) -> Result<(), OAuthStoreError> {
        if self.failing_saves {
            return Err(OAuthStoreError);
        }
        self.stored.lock().unwrap().push(code.clone());
        Ok(())
    }

    async fn revoke(&self, id: &TokenId) -> Result<bool, OAuthStoreError> {
        if self.failing_saves {
            return Err(OAuthStoreError);
        }
        if self.lost_claims {
            return Ok(false);
        }
        let mut stored = self.stored.lock().unwrap();
        let found = stored.iter_mut().find(|code| &code.id == id);
        let won = found.is_some_and(|code| !std::mem::replace(&mut code.revoked, true));
        drop(stored);
        Ok(won)
    }

    async fn clear_expired(&self) -> Result<u64, OAuthStoreError> {
        Ok(0)
    }
}

/// Refresh tokens in a list, which can be made to fail.
#[derive(Debug, Default)]
pub(crate) struct FakeRefreshTokens {
    pub(crate) stored: Mutex<Vec<RefreshToken>>,
    pub(crate) failing: bool,
}

#[async_trait::async_trait]
impl RefreshTokenRepository for FakeRefreshTokens {
    async fn find(&self, id: &TokenId) -> Result<Option<RefreshToken>, OAuthStoreError> {
        Ok(self
            .stored
            .lock()
            .unwrap()
            .iter()
            .find(|token| &token.id == id)
            .cloned())
    }

    async fn save(&self, token: &RefreshToken) -> Result<(), OAuthStoreError> {
        if self.failing {
            return Err(OAuthStoreError);
        }
        self.stored.lock().unwrap().push(token.clone());
        Ok(())
    }

    async fn revoke(&self, id: &TokenId) -> Result<bool, OAuthStoreError> {
        let mut stored = self.stored.lock().unwrap();
        let found = stored.iter_mut().find(|token| &token.id == id);
        let won = found.is_some_and(|token| !std::mem::replace(&mut token.revoked, true));
        drop(stored);
        Ok(won)
    }

    async fn clear_expired(&self) -> Result<u64, OAuthStoreError> {
        Ok(0)
    }
}

/// The revoker of the authorization codes over the fakes of the tokens: it marks a code as
/// replayed and revokes the refresh tokens that descend from it and their access tokens.
#[derive(Debug)]
pub(crate) struct FakeCredentials {
    refresh_tokens: Arc<FakeRefreshTokens>,
    access_tokens: Arc<FakeTokens>,
    /// The codes that were replayed.
    pub(crate) replayed: Mutex<Vec<TokenId>>,
    /// Every revocation fails.
    pub(crate) failing: bool,
    /// Every code counts as replayed once it is claimed: a second redemption raced the first.
    pub(crate) racing: bool,
}

impl FakeCredentials {
    fn check(&self) -> Result<(), OAuthStoreError> {
        if self.failing {
            return Err(OAuthStoreError);
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl CredentialsRevoker for FakeCredentials {
    async fn revoke_for_user(&self, _user_identifier: &str) -> Result<(), OAuthStoreError> {
        Err(OAuthStoreError)
    }

    async fn revoke_for_client(&self, _client: &ClientId) -> Result<(), OAuthStoreError> {
        Err(OAuthStoreError)
    }

    async fn revoke_for_user_and_client(
        &self,
        _user_identifier: &str,
        _client: &ClientId,
    ) -> Result<(), OAuthStoreError> {
        Err(OAuthStoreError)
    }

    async fn family_generation(
        &self,
        _user_identifier: &str,
        _client: &ClientId,
    ) -> Result<i64, OAuthStoreError> {
        Ok(0)
    }

    async fn revoke_for_authorization_code(&self, code: &TokenId) -> Result<(), OAuthStoreError> {
        self.check()?;
        self.replayed.lock().unwrap().push(code.clone());
        let mut linked = Vec::new();
        for token in self.refresh_tokens.stored.lock().unwrap().iter_mut() {
            if token.authorization_code.as_ref() == Some(code) {
                token.revoked = true;
                linked.extend(token.access_token.clone());
            }
        }
        for access in self.access_tokens.saved.lock().unwrap().iter_mut() {
            if linked.contains(&access.id) {
                access.revoked = true;
            }
        }
        Ok(())
    }

    async fn authorization_code_replayed(&self, code: &TokenId) -> Result<bool, OAuthStoreError> {
        self.check()?;
        Ok(self.racing || self.replayed.lock().unwrap().contains(code))
    }
}

/// The ports that a test of the authorization flow turns.
#[derive(Debug, Clone, Copy, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one switch per port that a test makes fail"
)]
pub(crate) struct Faults {
    pub(crate) registry: bool,
    pub(crate) codes: bool,
    pub(crate) code_saves: bool,
    pub(crate) refresh_tokens: bool,
    pub(crate) sealer: bool,
    pub(crate) access_tokens: bool,
    pub(crate) signer: bool,
    /// Another request claims every code first.
    pub(crate) lost_claims: bool,
    /// Every revocation of the tokens of a code fails.
    pub(crate) code_revocations: bool,
    /// A second redemption of every code raced the first.
    pub(crate) racing_replays: bool,
    /// The account of every user is removed while tokens are stored.
    pub(crate) removed_owners: bool,
    /// No user has an account.
    pub(crate) absent_owners: bool,
    /// The accounts cannot be asked for.
    pub(crate) owners: bool,
    /// The accounts cannot be asked for once tokens are stored.
    pub(crate) settled_owners: bool,
    /// The credentials of every account are ended while tokens are stored.
    pub(crate) credentials_ended: bool,
}

/// An authorization server over in-memory ports.
#[derive(Debug)]
pub(crate) struct Server {
    pub(crate) fixture: Fixture,
    pub(crate) codes: Arc<FakeCodes>,
    pub(crate) refresh_tokens: Arc<FakeRefreshTokens>,
    pub(crate) credentials: Arc<FakeCredentials>,
    pub(crate) clock: Arc<FakeClock>,
    pub(crate) ports: AuthorizePorts,
    pub(crate) endpoint: AuthorizeEndpoint,
    pub(crate) grant: AuthorizationCodeGrant,
}

/// The lifetime of an authorization code in the tests (`AUTH_CODE_TTL`).
pub(crate) const CODE_TTL: Duration = Duration::from_mins(10);

/// The lifetime of a refresh token in the tests.
pub(crate) const REFRESH_TTL: Duration = Duration::from_hours(24 * 30);

/// A server over `clients` whose consent is `consent` and whose ports fail as `faults` say.
pub(crate) fn server(
    clients: Vec<Client>,
    consent: Arc<dyn AuthorizationConsent>,
    faults: Faults,
) -> Server {
    let fault = if faults.registry {
        Fault::Registry
    } else if faults.access_tokens {
        Fault::Tokens
    } else if faults.signer {
        Fault::Signer
    } else {
        Fault::None
    };
    let registry = Arc::new(FakeClients {
        clients: Mutex::new(clients.clone()),
        failing: faults.registry,
    });
    let fixture = fixture(clients, fault, SETTINGS);
    let codes = Arc::new(FakeCodes {
        failing_finds: faults.codes,
        failing_saves: faults.codes || faults.code_saves,
        lost_claims: faults.lost_claims,
        ..FakeCodes::default()
    });
    let refresh_tokens = Arc::new(FakeRefreshTokens {
        failing: faults.refresh_tokens,
        ..FakeRefreshTokens::default()
    });
    let credentials = Arc::new(FakeCredentials {
        refresh_tokens: Arc::clone(&refresh_tokens),
        access_tokens: Arc::clone(&fixture.tokens),
        replayed: Mutex::default(),
        failing: faults.code_revocations,
        racing: faults.racing_replays,
    });
    let clock = Arc::new(FakeClock::at(now()));
    let sealer: Arc<dyn PayloadSealer> = Arc::new(FakeSealer {
        failing: faults.sealer,
    });
    let ids = Arc::new(SequenceUuidGenerator::starting_at(100));
    let ports = AuthorizePorts {
        clients: registry,
        codes: Arc::<FakeCodes>::clone(&codes),
        sealer: Arc::clone(&sealer),
        consent,
        clock: Arc::<FakeClock>::clone(&clock),
        ids: Arc::<SequenceUuidGenerator>::clone(&ids),
    };
    let endpoint = AuthorizeEndpoint::new(ports.clone(), CODE_TTL);
    let grant = AuthorizationCodeGrant::new(AuthorizationCodePorts {
        clients: Arc::clone(&fixture.authenticator),
        codes: Arc::<FakeCodes>::clone(&codes),
        credentials: Arc::<FakeCredentials>::clone(&credentials),
        sealer: Arc::clone(&sealer),
        access_tokens: Arc::clone(&fixture.issuance),
        owners: Arc::new(FakeOwners {
            removed: faults.removed_owners,
            absent: faults.absent_owners,
            failing: faults.owners,
            settled_failing: faults.settled_owners,
            credentials_ended: faults.credentials_ended,
        }),
        challenges: Arc::new(FakeDigest),
        refresh_tokens: Arc::new(RefreshTokenIssuance::new(
            Arc::<FakeRefreshTokens>::clone(&refresh_tokens),
            sealer,
            Arc::<FakeClock>::clone(&clock),
            ids,
            REFRESH_TTL,
        )),
        clock: Arc::<FakeClock>::clone(&clock),
    });
    Server {
        fixture,
        codes,
        refresh_tokens,
        credentials,
        clock,
        ports,
        endpoint,
        grant,
    }
}

/// A server whose consent is implicit and whose ports work.
pub(crate) fn working_server(clients: Vec<Client>) -> Server {
    server(clients, Arc::new(ImplicitConsent), Faults::default())
}

/// The value of the query parameter `name` of a redirect `location`, decoded.
pub(crate) fn parameter(location: &str, name: &str) -> Option<String> {
    let query = location
        .split_once('?')
        .map(|(_, query)| query)
        .or_else(|| location.split_once('#').map(|(_, fragment)| fragment))?;
    form_pairs(query)
        .into_iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
}

/// The accounts of the users: one per address, which can be removed, changed while a request is
/// served, or unavailable.
#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one switch per state of the accounts that a test sets"
)]
struct FakeOwners {
    removed: bool,
    absent: bool,
    failing: bool,
    settled_failing: bool,
    credentials_ended: bool,
}

#[async_trait::async_trait]
impl OwnerDirectory for FakeOwners {
    async fn account(
        &self,
        _identifier: &str,
    ) -> Result<Option<Account>, OwnerDirectoryUnavailable> {
        if self.failing {
            return Err(OwnerDirectoryUnavailable);
        }
        Ok((!self.absent).then(|| Account {
            id: "account-1".to_owned(),
            credentials_epoch: 0,
        }))
    }

    async fn settled_account(
        &self,
        identifier: &str,
    ) -> Result<Option<Account>, OwnerDirectoryUnavailable> {
        if self.settled_failing {
            return Err(OwnerDirectoryUnavailable);
        }
        let found = self.account(identifier).await?;
        Ok(found.filter(|_| !self.removed).map(|account| Account {
            credentials_epoch: account
                .credentials_epoch
                .saturating_add(i64::from(self.credentials_ended)),
            ..account
        }))
    }
}

/// A digest that knows the example of RFC 7636 appendix B and treats any other verifier as its own
/// challenge, so that the application does not need a hash function of its own.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FakeDigest;

impl ChallengeDigest for FakeDigest {
    fn s256(&self, verifier: &str) -> String {
        if verifier == "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk" {
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM".to_owned()
        } else {
            format!("digest-of-{verifier}")
        }
    }

    fn equal(&self, left: &str, right: &str) -> bool {
        left == right
    }
}
