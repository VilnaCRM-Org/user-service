//! The state of one social flow and the ports that start it and consume it.
//!
//! A flow starts with a random state, a PKCE verifier and a random flow-binding token. The state
//! is stored for 600 s with the verifier and the hash of the binding token; the browser gets the
//! binding token in the `oauth_flow_binding` cookie, so a callback that does not come from the
//! browser that started the flow is refused. The state is consumed by the callback, once.

use std::time::{Duration, SystemTime};

use super::error::SocialFlowError;
use super::provider::SocialProvider;

/// The name of the cookie that binds a flow to the browser that started it.
pub const FLOW_BINDING_COOKIE: &str = "oauth_flow_binding";

/// The path of the cookie: only the social routes see it.
pub const FLOW_COOKIE_PATH: &str = "/api/auth/social";

/// How long a state lives, and the lifetime of the cookie (`OAUTH_STATE_TTL_SECONDS`).
pub const STATE_TTL: Duration = Duration::from_mins(10);

/// The user and the session that started a link flow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkContext {
    /// The user that links the provider account.
    pub user_id: String,
    /// The session that started the flow; a callback after the session ended links nothing.
    pub session_id: String,
}

/// What is stored under a state.
#[derive(Clone, PartialEq, Eq)]
pub struct FlowState {
    /// The provider the state was issued for.
    pub provider: SocialProvider,
    /// The PKCE verifier; the provider receives its S256 challenge.
    pub code_verifier: String,
    /// The SHA-256 of the flow-binding token, in lower-case hexadecimal.
    pub flow_binding_hash: String,
    /// The redirect URI of the flow.
    pub redirect_uri: String,
    /// When the flow started.
    pub created_at: SystemTime,
    /// Set for a link flow.
    pub link: Option<LinkContext>,
}

impl std::fmt::Debug for FlowState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FlowState")
            .field("provider", &self.provider)
            .field("redirect_uri", &self.redirect_uri)
            .field("created_at", &self.created_at)
            .field("link", &self.link)
            .finish_non_exhaustive()
    }
}

/// A request to start a flow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowRequest {
    /// The provider as the URL names it; unknown names are refused.
    pub provider: String,
    /// The redirect URI recorded in the state.
    pub redirect_uri: String,
    /// Set to start a link flow for a signed-in user.
    pub link: Option<LinkContext>,
}

/// A started flow.
#[derive(Clone, PartialEq, Eq)]
pub struct StartedFlow {
    /// Where to send the browser.
    pub authorization_url: String,
    /// The state, as sent to the provider.
    pub state: String,
    /// The value of the `oauth_flow_binding` cookie.
    pub flow_binding_token: String,
}

impl std::fmt::Debug for StartedFlow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StartedFlow")
            .field("authorization_url", &self.authorization_url)
            .finish_non_exhaustive()
    }
}

/// Keeps the states of the flows that are under way.
#[async_trait::async_trait]
pub trait FlowStateStore: std::fmt::Debug + Send + Sync {
    /// Stores `flow` under `state` for `ttl`.
    ///
    /// # Errors
    ///
    /// [`SocialFlowError::StateStoreUnavailable`] when the store cannot answer.
    async fn save(
        &self,
        state: &str,
        flow: &FlowState,
        ttl: Duration,
    ) -> Result<(), SocialFlowError>;

    /// Removes the state and returns what was stored, atomically: of any number of callbacks with
    /// one state, exactly one gets it. `None` for an unknown, expired or consumed state.
    ///
    /// # Errors
    ///
    /// [`SocialFlowError::StateStoreUnavailable`] when the store cannot answer,
    /// [`SocialFlowError::InvalidState`] when what is stored cannot be read.
    async fn consume(&self, state: &str) -> Result<Option<FlowState>, SocialFlowError>;
}

/// Starts a flow and consumes its state when the provider calls back.
#[async_trait::async_trait]
pub trait SocialFlows: std::fmt::Debug + Send + Sync {
    /// Creates the state, the PKCE pair and the binding token, stores the state and builds the
    /// authorization URL.
    ///
    /// # Errors
    ///
    /// [`SocialFlowError::UnsupportedProvider`] for another provider,
    /// [`SocialFlowError::StateStoreUnavailable`] when the state cannot be stored.
    async fn start(&self, request: &FlowRequest) -> Result<StartedFlow, SocialFlowError>;

    /// Consumes `state` for `provider` and checks it against the binding token of the browser. The
    /// state is gone after this call whether the checks pass or not.
    ///
    /// # Errors
    ///
    /// [`SocialFlowError::InvalidState`] for an unknown, consumed or foreign state,
    /// [`SocialFlowError::ProviderMismatch`] for a state of another provider,
    /// [`SocialFlowError::StateStoreUnavailable`] when the store cannot answer.
    async fn consume(
        &self,
        provider: &str,
        state: &str,
        flow_binding: &str,
    ) -> Result<FlowState, SocialFlowError>;
}

#[cfg(test)]
mod tests;
