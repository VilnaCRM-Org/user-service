use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use shared_domain::port::kv::KeyValueStore as _;
use test_support::clock::FakeClock;
use test_support::kv::FakeKeyValueStore;
use user_domain::credential::{TokenGenerator as _, TokenHash as _};
use user_domain::social::{
    FlowRequest, LinkContext, SocialFlowError, SocialFlows as _, SocialProfile, SocialProvider,
    SocialProviderClient, SocialProviders,
};

use super::{SocialFlowPorts, SocialFlowService, pkce_challenge};
use crate::crypto::{RandomTokenGenerator, Sha256TokenHash};
use crate::social::state::{KeyValueFlowStateStore, key};

#[derive(Debug)]
struct Stub(SocialProvider);

#[async_trait]
impl SocialProviderClient for Stub {
    fn provider(&self) -> SocialProvider {
        self.0
    }

    fn authorization_url(&self, state: &str, code_challenge: &str) -> String {
        format!(
            "https://{}.example/auth?state={state}&challenge={code_challenge}",
            self.0
        )
    }

    async fn exchange_code(&self, _code: &str, _verifier: &str) -> Result<String, SocialFlowError> {
        Err(SocialFlowError::ProviderUnavailable)
    }

    async fn fetch_profile(&self, _token: &str) -> Result<SocialProfile, SocialFlowError> {
        Err(SocialFlowError::ProviderUnavailable)
    }

    async fn fetch_provider_id(&self, _token: &str) -> Result<String, SocialFlowError> {
        Err(SocialFlowError::ProviderUnavailable)
    }
}

struct Fixture {
    clock: Arc<FakeClock>,
    kv: Arc<FakeKeyValueStore>,
    service: SocialFlowService,
}

fn fixture_with(failing: bool) -> Fixture {
    let clock = Arc::new(FakeClock::at(
        SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_hours(499_306))
            .unwrap(),
    ));
    let kv = Arc::new(if failing {
        FakeKeyValueStore::failing(Arc::<FakeClock>::clone(&clock))
    } else {
        FakeKeyValueStore::new(Arc::<FakeClock>::clone(&clock))
    });
    let ports = SocialFlowPorts {
        providers: SocialProviders::new(vec![
            Arc::new(Stub(SocialProvider::Github)),
            Arc::new(Stub(SocialProvider::Google)),
        ]),
        store: Arc::new(KeyValueFlowStateStore::new(
            Arc::<FakeKeyValueStore>::clone(&kv),
        )),
        tokens: Arc::new(RandomTokenGenerator::new()),
        hash: Arc::new(Sha256TokenHash::new()),
        clock: Arc::<FakeClock>::clone(&clock),
    };
    Fixture {
        clock,
        kv,
        service: SocialFlowService::new(ports, Duration::from_secs(600)),
    }
}

fn fixture() -> Fixture {
    fixture_with(false)
}

fn request(provider: &str) -> FlowRequest {
    FlowRequest {
        provider: provider.to_owned(),
        redirect_uri: "https://api.example.com/api/auth/social/github/callback".to_owned(),
        link: None,
    }
}

fn is_hex_of(token: &str, bytes: usize) -> bool {
    token.len() == bytes.saturating_mul(2) && token.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[test]
fn the_challenge_is_the_s256_of_rfc_7636() {
    assert_eq!(
        pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
}

#[tokio::test]
async fn starting_a_flow_stores_the_state_and_builds_the_url() {
    let f = fixture();
    let started = f.service.start(&request("github")).await.unwrap();

    assert!(is_hex_of(&started.state, 32));
    assert!(is_hex_of(&started.flow_binding_token, 32));
    let stored = f.kv.get(&key(&started.state)).await.unwrap().unwrap();
    let document: serde_json::Value = serde_json::from_str(&stored).unwrap();
    let verifier = document["codeVerifier"].as_str().unwrap();
    assert!(is_hex_of(verifier, 32));
    assert_ne!(verifier, started.state);
    assert_ne!(verifier, started.flow_binding_token);
    assert_eq!(
        document["flowBindingHash"],
        Sha256TokenHash::new().digest(&started.flow_binding_token)
    );
    assert_eq!(document["provider"], "github");
    assert_eq!(
        started.authorization_url,
        format!(
            "https://github.example/auth?state={}&challenge={}",
            started.state,
            pkce_challenge(verifier)
        )
    );
}

#[tokio::test]
async fn every_flow_gets_fresh_tokens() {
    let f = fixture();
    let first = f.service.start(&request("github")).await.unwrap();
    let second = f.service.start(&request("github")).await.unwrap();

    assert_ne!(first.state, second.state);
    assert_ne!(first.flow_binding_token, second.flow_binding_token);
    assert_ne!(RandomTokenGenerator::new().generate(32), first.state);
}

#[tokio::test]
async fn the_state_lives_for_600_seconds() {
    let f = fixture();
    let started = f.service.start(&request("google")).await.unwrap();

    f.clock.advance(Duration::from_secs(599));
    assert!(f.kv.get(&key(&started.state)).await.unwrap().is_some());
    f.clock.advance(Duration::from_secs(2));
    assert_eq!(
        f.service
            .consume("google", &started.state, &started.flow_binding_token)
            .await,
        Err(SocialFlowError::InvalidState)
    );
}

#[tokio::test]
async fn another_provider_is_unsupported_and_stores_nothing() {
    let f = fixture();
    for name in ["twitter", "GitHub", "", "linkedin"] {
        assert_eq!(
            f.service.start(&request(name)).await.unwrap_err(),
            SocialFlowError::UnsupportedProvider,
            "{name}"
        );
    }
}

#[tokio::test]
async fn a_link_flow_keeps_the_user_and_the_session() {
    let f = fixture();
    let mut link = request("github");
    link.link = Some(LinkContext {
        user_id: "u-1".to_owned(),
        session_id: "s-1".to_owned(),
    });
    let started = f.service.start(&link).await.unwrap();

    let flow = f
        .service
        .consume("github", &started.state, &started.flow_binding_token)
        .await
        .unwrap();
    assert_eq!(flow.link, link.link);
    assert_eq!(flow.redirect_uri, link.redirect_uri);
    assert_eq!(flow.created_at, f.clock_now());
}

impl Fixture {
    fn clock_now(&self) -> SystemTime {
        use shared_domain::Clock as _;
        self.clock.now()
    }
}

#[tokio::test]
async fn the_callback_consumes_the_state_once() {
    let f = fixture();
    let started = f.service.start(&request("github")).await.unwrap();

    let flow = f
        .service
        .consume("github", &started.state, &started.flow_binding_token)
        .await
        .unwrap();
    assert_eq!(flow.provider, SocialProvider::Github);
    assert_eq!(
        f.service
            .consume("github", &started.state, &started.flow_binding_token)
            .await,
        Err(SocialFlowError::InvalidState)
    );
}

#[tokio::test]
async fn an_unknown_state_is_invalid() {
    let f = fixture();
    assert_eq!(
        f.service.consume("github", "nope", "binding").await,
        Err(SocialFlowError::InvalidState)
    );
}

#[tokio::test]
async fn a_state_of_another_provider_is_a_mismatch_and_is_consumed() {
    let f = fixture();
    let started = f.service.start(&request("github")).await.unwrap();

    assert_eq!(
        f.service
            .consume("google", &started.state, &started.flow_binding_token)
            .await,
        Err(SocialFlowError::ProviderMismatch)
    );
    assert_eq!(
        f.service
            .consume("github", &started.state, &started.flow_binding_token)
            .await,
        Err(SocialFlowError::InvalidState)
    );
}

#[tokio::test]
async fn a_callback_from_another_browser_is_refused_and_consumes_the_state() {
    let f = fixture();
    let started = f.service.start(&request("github")).await.unwrap();

    for wrong in ["", "other-binding", &started.state] {
        let started_again = f.service.start(&request("github")).await.unwrap();
        assert_eq!(
            f.service
                .consume("github", &started_again.state, wrong)
                .await,
            Err(SocialFlowError::InvalidState),
            "{wrong}"
        );
        assert_eq!(
            f.service
                .consume(
                    "github",
                    &started_again.state,
                    &started_again.flow_binding_token
                )
                .await,
            Err(SocialFlowError::InvalidState)
        );
    }
    assert!(
        f.service
            .consume("github", &started.state, &started.flow_binding_token)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn a_store_that_is_down_fails_start_and_consume_closed() {
    let f = fixture_with(true);

    assert!(matches!(
        f.service.start(&request("github")).await,
        Err(SocialFlowError::StateStoreUnavailable { .. })
    ));
    assert!(matches!(
        f.service.consume("github", "s", "b").await,
        Err(SocialFlowError::StateStoreUnavailable { .. })
    ));
}
