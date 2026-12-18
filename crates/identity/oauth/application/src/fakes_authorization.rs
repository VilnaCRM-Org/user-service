//! In-memory ports and builders for the tests of the authorization endpoint and of the
//! `authorization_code` grant.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use oauth_domain::client::Client;
use oauth_domain::code::AuthorizationCode;
use oauth_domain::pkce::ChallengeDigest;
use oauth_domain::repository::{
    AuthorizationCodeRepository, OAuthStoreError, RefreshTokenRepository,
};
use oauth_domain::token::{RefreshToken, TokenId};
use shared_application::rate_limit::text::form_pairs;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;

use crate::authorize_endpoint::consent::{AuthorizationConsent, ImplicitConsent};
use crate::authorize_endpoint::{AuthorizeEndpoint, AuthorizePorts};
use crate::fakes::{FakeClients, Fault, Fixture, SETTINGS, fixture, now};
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
        let mut stored = self.stored.lock().unwrap();
        stored.retain(|known| known.id != code.id);
        stored.push(code.clone());
        drop(stored);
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
}

/// An authorization server over in-memory ports.
#[derive(Debug)]
pub(crate) struct Server {
    pub(crate) fixture: Fixture,
    pub(crate) codes: Arc<FakeCodes>,
    pub(crate) refresh_tokens: Arc<FakeRefreshTokens>,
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
        sealer: Arc::clone(&sealer),
        access_tokens: Arc::clone(&fixture.issuance),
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
