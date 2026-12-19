//! The providers that are switched on, built from the settings of the service.

use std::sync::Arc;

use user_domain::social::{SocialProvider, SocialProviderClient, SocialProviders};

use super::client::{InvalidProviderSettings, OAuthProviderClient, ProviderCredentials};
use super::http::{HttpBudget, ProviderHttp};
use super::urls::ProviderUrls;

/// The settings of the four providers and of the provider HTTP budget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocialSettings {
    /// The GitHub application.
    pub github: ProviderCredentials,
    /// The Google application.
    pub google: ProviderCredentials,
    /// The Facebook application.
    pub facebook: ProviderCredentials,
    /// The Twitter application.
    pub twitter: ProviderCredentials,
    /// The Facebook Graph API version, `v19.0`.
    pub facebook_graph_api_version: String,
    /// The timeouts and the retries of the provider calls.
    pub budget: HttpBudget,
    /// A stand-in for the four providers (`ProviderUrls::sandbox`); `None` talks to the providers
    /// on the internet. Production configuration refuses it.
    pub provider_base_url: Option<String>,
}

impl SocialSettings {
    /// The clients of the four providers, in registration order. As in PHP, a provider without a
    /// client id is registered all the same: its flow starts and the provider refuses the
    /// application.
    ///
    /// # Errors
    ///
    /// [`InvalidProviderSettings::GraphVersion`] when Facebook is on and its Graph API version is
    /// not of the form `v19.0`, [`InvalidProviderSettings::Url`] for a redirect URI that is no
    /// URL, and the error of the HTTP client when it cannot be built.
    pub fn providers(&self) -> Result<SocialProviders, InvalidProviderSettings> {
        let http = Arc::new(ProviderHttp::new(self.budget)?);
        let mut clients: Vec<Arc<dyn SocialProviderClient>> = Vec::new();
        for provider in SocialProvider::ALL {
            let credentials = self.credentials(provider);
            let version = self.checked_version(provider)?;
            let urls = self.provider_base_url.as_deref().map_or_else(
                || ProviderUrls::production(provider, &version),
                |base| ProviderUrls::sandbox(provider, base),
            );
            clients.push(Arc::new(OAuthProviderClient::new(
                provider,
                credentials.clone(),
                urls,
                Arc::clone(&http),
            )?));
        }
        Ok(SocialProviders::new(clients))
    }

    const fn credentials(&self, provider: SocialProvider) -> &ProviderCredentials {
        match provider {
            SocialProvider::Github => &self.github,
            SocialProvider::Google => &self.google,
            SocialProvider::Facebook => &self.facebook,
            SocialProvider::Twitter => &self.twitter,
        }
    }

    /// The Graph API version, checked when `provider` is Facebook.
    fn checked_version(&self, provider: SocialProvider) -> Result<String, InvalidProviderSettings> {
        let version = self.facebook_graph_api_version.clone();
        if matches!(provider, SocialProvider::Facebook) && !is_graph_version(&version) {
            return Err(InvalidProviderSettings::GraphVersion);
        }
        Ok(version)
    }
}

/// `v` and a number, a dot and a number: `v19.0`.
fn is_graph_version(version: &str) -> bool {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    version
        .strip_prefix('v')
        .and_then(|numbers| numbers.split_once('.'))
        .is_some_and(|(major, minor)| digits(major) && digits(minor))
}

#[cfg(test)]
mod tests;
