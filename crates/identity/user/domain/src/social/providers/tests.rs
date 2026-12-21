use std::sync::Arc;

use super::{SocialProviderClient, SocialProviders};
use crate::social::{SocialFlowError, SocialProfile, SocialProvider};

#[derive(Debug)]
struct Stub(SocialProvider);

#[async_trait::async_trait]
impl SocialProviderClient for Stub {
    fn provider(&self) -> SocialProvider {
        self.0
    }

    fn authorization_url(&self, state: &str, code_challenge: &str) -> String {
        format!("{}?{state}&{code_challenge}", self.0)
    }

    async fn exchange_code(&self, _code: &str, _verifier: &str) -> Result<String, SocialFlowError> {
        Ok("token".to_owned())
    }

    async fn fetch_profile(&self, _token: &str) -> Result<SocialProfile, SocialFlowError> {
        Err(SocialFlowError::EmailUnavailable)
    }

    async fn fetch_provider_id(&self, _token: &str) -> Result<String, SocialFlowError> {
        Ok("1".to_owned())
    }
}

fn registry(providers: &[SocialProvider]) -> SocialProviders {
    SocialProviders::new(
        providers
            .iter()
            .map(|provider| -> Arc<dyn SocialProviderClient> { Arc::new(Stub(*provider)) })
            .collect(),
    )
}

#[test]
fn a_registered_provider_is_found_by_its_exact_name() {
    let providers = registry(&[SocialProvider::Github, SocialProvider::Google]);
    let client = providers.get("google").expect("registered");
    assert_eq!(client.provider(), SocialProvider::Google);
    assert_eq!(client.authorization_url("s", "c"), "google?s&c");
}

#[test]
fn another_name_or_a_provider_that_is_off_is_unsupported() {
    let providers = registry(&[SocialProvider::Github]);
    for name in ["facebook", "GitHub", "", "linkedin"] {
        assert_eq!(
            providers.get(name).unwrap_err(),
            SocialFlowError::UnsupportedProvider
        );
    }
}

#[test]
fn a_provider_given_twice_keeps_its_first_client() {
    let providers = registry(&[
        SocialProvider::Github,
        SocialProvider::Github,
        SocialProvider::Twitter,
    ]);
    assert_eq!(
        providers.supported(),
        [SocialProvider::Github, SocialProvider::Twitter]
    );
}

#[test]
fn no_providers_support_nothing() {
    assert_eq!(SocialProviders::default().supported().len(), 0);
    assert!(SocialProviders::default().get("github").is_err());
}
