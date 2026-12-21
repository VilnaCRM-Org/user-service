//! Steps of the social sign-in, in the wording of `oauth_social.feature`.
//!
//! The providers are the deterministic ones of the PHP test environment
//! (`DeterministicOAuthProvider`): the code of the callback names the account, so no scenario
//! talks to a provider. The authorization URL points to `oauth.mock.example`, which nobody opens.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use cucumber::{given, then, when};
use user_domain::social::{
    SocialFlowError, SocialProfile, SocialProvider, SocialProviderClient, SocialProviders,
};
use user_domain::user::normalize_email;

use crate::world::{AppWorld, Outgoing};

/// The code for which the token exchange fails.
const PROVIDER_ERROR_CODE: &str = "provider-error";
/// The code for which the provider shares no address.
const NO_EMAIL_CODE: &str = "no-email";
/// The code for which the provider does not verify the address.
const UNVERIFIED_EMAIL_CODE: &str = "unverified-email";

/// What the steps of a scenario stored from the responses: states and cookies by name.
#[derive(Debug, Default)]
pub(crate) struct SocialScenario {
    pub(super) states: BTreeMap<String, String>,
    pub(super) cookies: BTreeMap<String, String>,
}

/// A provider that answers from the code of the callback.
#[derive(Debug)]
struct DeterministicProvider {
    provider: SocialProvider,
}

/// Lower case, runs of other characters as one `-`, trimmed; `oauth-user` when nothing is left.
fn slugify(value: &str) -> String {
    let mut slug = String::new();
    for character in value.to_lowercase().chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "oauth-user".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// The provider account id of the deterministic provider for the `code` of its callback.
pub(super) fn account_id(provider: &str, code: &str) -> String {
    format!("{}-id", slugify(&format!("{provider}-{code}")))
}

fn ucfirst(text: &str) -> String {
    let mut characters = text.chars();
    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(characters).collect()
    })
}

#[async_trait]
impl SocialProviderClient for DeterministicProvider {
    fn provider(&self) -> SocialProvider {
        self.provider
    }

    fn authorization_url(&self, state: &str, code_challenge: &str) -> String {
        format!(
            "https://oauth.mock.example/{provider}/authorize?state={state}&provider={provider}&code_challenge={code_challenge}&code_challenge_method=S256",
            provider = self.provider
        )
    }

    async fn exchange_code(
        &self,
        code: &str,
        _code_verifier: &str,
    ) -> Result<String, SocialFlowError> {
        if code == PROVIDER_ERROR_CODE {
            Err(SocialFlowError::ProviderUnavailable)
        } else {
            Ok(code.to_owned())
        }
    }

    async fn fetch_profile(&self, access_token: &str) -> Result<SocialProfile, SocialFlowError> {
        match access_token {
            NO_EMAIL_CODE => Err(SocialFlowError::EmailUnavailable),
            UNVERIFIED_EMAIL_CODE => Err(SocialFlowError::UnverifiedProviderEmail),
            scenario => {
                let slug = slugify(&format!("{}-{scenario}", self.provider));
                Ok(SocialProfile {
                    provider_id: format!("{slug}-id"),
                    email: format!("{slug}@oauth.example.test"),
                    name: ucfirst(&slugify(scenario).replace('-', " ")),
                    email_verified: true,
                })
            }
        }
    }

    async fn fetch_provider_id(&self, access_token: &str) -> Result<String, SocialFlowError> {
        Ok(format!(
            "{}-id",
            slugify(&format!("{}-{access_token}", self.provider))
        ))
    }
}

/// The four deterministic providers.
pub(crate) fn providers() -> SocialProviders {
    SocialProviders::new(
        SocialProvider::ALL
            .into_iter()
            .map(|provider| {
                let client: Arc<dyn SocialProviderClient> =
                    Arc::new(DeterministicProvider { provider });
                client
            })
            .collect(),
    )
}

#[given(regex = r#"^user with email "([^"]*)" is confirmed$"#)]
async fn user_is_confirmed(world: &mut AppWorld, email: String) {
    sqlx::query("UPDATE users SET confirmed = true WHERE normalized_email = $1")
        .bind(normalize_email(&email))
        .execute(&mut world.connect().await)
        .await
        .expect("the flag is stored");
}

#[given(regex = r#"^user with email "([^"]*)" is not confirmed$"#)]
async fn user_is_not_confirmed(world: &mut AppWorld, email: String) {
    sqlx::query("UPDATE users SET confirmed = false WHERE normalized_email = $1")
        .bind(normalize_email(&email))
        .execute(&mut world.connect().await)
        .await
        .expect("the flag is stored");
}

#[then(expr = "I store the OAuth state from the redirect location as {string}")]
fn store_state(world: &mut AppWorld, name: String) {
    let location = world
        .reply()
        .header_values("location")
        .first()
        .map(|value| (*value).to_owned())
        .expect("the response redirects");
    let state = location
        .split_once('?')
        .map(|(_, query)| query)
        .and_then(|query| {
            query
                .split('&')
                .find_map(|pair| pair.strip_prefix("state="))
        })
        .expect("the location carries a state")
        .to_owned();
    world.social.states.insert(name, state);
}

#[then(expr = "I store the {string} cookie from the response as {string}")]
fn store_cookie(world: &mut AppWorld, cookie: String, name: String) {
    let prefix = format!("{cookie}=");
    let value = world
        .reply()
        .header_values("set-cookie")
        .into_iter()
        .find_map(|header| header.strip_prefix(&prefix))
        .and_then(|rest| rest.split(';').next())
        .expect("the cookie is set")
        .to_owned();
    world.social.cookies.insert(name, value);
}

#[when(
    expr = "I complete social OAuth for provider {string} with code {string} using stored state {string} and cookie {string}"
)]
async fn complete(
    world: &mut AppWorld,
    provider: String,
    code: String,
    state: String,
    cookie: String,
) {
    let state = world
        .social
        .states
        .get(&state)
        .expect("a stored state")
        .clone();
    let binding = world
        .social
        .cookies
        .get(&cookie)
        .expect("a stored cookie")
        .clone();
    world.set_request_cookie(&format!("__Host-oauth_flow_binding={binding}"));
    let path = format!("/api/auth/social/{provider}/callback?code={code}&state={state}");
    // The browser that comes back from the provider presents no access token.
    world.deliver(Outgoing::anonymous("GET", &path)).await;
}
