//! The clients of the providers and the registry that finds them.

use std::sync::Arc;

use super::error::SocialFlowError;
use super::profile::SocialProfile;
use super::provider::SocialProvider;

/// The client of one provider: it builds the authorization URL, exchanges the code and reads the
/// account.
///
/// Every failure of the provider is [`SocialFlowError::ProviderUnavailable`] (or the more specific
/// e-mail refusals); the provider's own message is logged by the adapter and never returned.
#[async_trait::async_trait]
pub trait SocialProviderClient: std::fmt::Debug + Send + Sync {
    /// The provider this client talks to.
    fn provider(&self) -> SocialProvider;

    /// The authorization URL for `state`, with the S256 `code_challenge` of the flow.
    fn authorization_url(&self, state: &str, code_challenge: &str) -> String;

    /// Exchanges the authorization `code` for an access token, proving the flow with
    /// `code_verifier`.
    ///
    /// # Errors
    ///
    /// [`SocialFlowError::ProviderUnavailable`] when the provider fails or is too slow.
    async fn exchange_code(
        &self,
        code: &str,
        code_verifier: &str,
    ) -> Result<String, SocialFlowError>;

    /// The normalised account of the access token, with its e-mail address.
    ///
    /// # Errors
    ///
    /// [`SocialFlowError::ProviderUnavailable`] when the provider fails,
    /// [`SocialFlowError::EmailUnavailable`] when it shares no address,
    /// [`SocialFlowError::UnverifiedProviderEmail`] when it proves no verified address (GitHub and
    /// Google only; Facebook and Twitter answer a profile whose `email_verified` is false).
    async fn fetch_profile(&self, access_token: &str) -> Result<SocialProfile, SocialFlowError>;

    /// Only the identifier of the account: no e-mail is read or required.
    ///
    /// # Errors
    ///
    /// [`SocialFlowError::ProviderUnavailable`] when the provider fails.
    async fn fetch_provider_id(&self, access_token: &str) -> Result<String, SocialFlowError>;
}

/// The providers that are switched on.
#[derive(Debug, Clone, Default)]
pub struct SocialProviders {
    clients: Vec<Arc<dyn SocialProviderClient>>,
}

impl SocialProviders {
    /// The registry of `clients`; a provider given twice keeps its first client.
    #[must_use]
    pub fn new(clients: Vec<Arc<dyn SocialProviderClient>>) -> Self {
        let mut unique: Vec<Arc<dyn SocialProviderClient>> = Vec::with_capacity(clients.len());
        for client in clients {
            if !unique
                .iter()
                .any(|known| known.provider() == client.provider())
            {
                unique.push(client);
            }
        }
        Self { clients: unique }
    }

    /// The client of the provider named exactly `name`.
    ///
    /// # Errors
    ///
    /// [`SocialFlowError::UnsupportedProvider`] for a name that is not a provider that is switched
    /// on.
    pub fn get(&self, name: &str) -> Result<Arc<dyn SocialProviderClient>, SocialFlowError> {
        self.clients
            .iter()
            .find(|client| client.provider().as_str() == name)
            .cloned()
            .ok_or(SocialFlowError::UnsupportedProvider)
    }

    /// The providers that are switched on, in registration order.
    #[must_use]
    pub fn supported(&self) -> Vec<SocialProvider> {
        self.clients
            .iter()
            .map(|client| client.provider())
            .collect()
    }
}

#[cfg(test)]
mod tests;
