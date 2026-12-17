//! The start of a flow and the consumption of its state.
//!
//! A flow starts with three random tokens of 32 bytes in hexadecimal, as in the PHP service: the
//! state sent to the provider, the PKCE verifier and the flow-binding token that goes into the
//! cookie. The state is stored with the verifier and the SHA-256 of the binding token; the
//! provider receives the S256 challenge. A callback consumes the state, then the provider and the
//! binding token are checked: the state is gone whether they match or not.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest as _, Sha256};
use shared_domain::Clock;
use user_domain::credential::{TokenGenerator, TokenHash};
use user_domain::social::{
    FlowRequest, FlowState, FlowStateStore, SocialFlowError, SocialFlows, SocialProviders,
    StartedFlow,
};

/// How many random bytes each of the three tokens has.
const TOKEN_BYTES: usize = 32;

/// The ports a flow needs.
#[derive(Debug, Clone)]
pub struct SocialFlowPorts {
    /// The providers that are switched on.
    pub providers: SocialProviders,
    /// Where the states live.
    pub store: Arc<dyn FlowStateStore>,
    /// The source of the tokens.
    pub tokens: Arc<dyn TokenGenerator>,
    /// The hash of the binding token.
    pub hash: Arc<dyn TokenHash>,
    /// The clock of the creation time.
    pub clock: Arc<dyn Clock>,
}

/// Starts flows and consumes their states.
#[derive(Debug, Clone)]
pub struct SocialFlowService {
    ports: SocialFlowPorts,
    ttl: Duration,
}

impl SocialFlowService {
    /// The service over `ports`; a state lives for `ttl` (`OAUTH_STATE_TTL_SECONDS`, 600 s).
    #[must_use]
    pub const fn new(ports: SocialFlowPorts, ttl: Duration) -> Self {
        Self { ports, ttl }
    }

    async fn begin(&self, request: &FlowRequest) -> Result<StartedFlow, SocialFlowError> {
        let client = self.ports.providers.get(&request.provider)?;
        let state = self.ports.tokens.generate(TOKEN_BYTES);
        let code_verifier = self.ports.tokens.generate(TOKEN_BYTES);
        let flow_binding_token = self.ports.tokens.generate(TOKEN_BYTES);
        let flow = FlowState {
            provider: client.provider(),
            flow_binding_hash: self.ports.hash.digest(&flow_binding_token),
            redirect_uri: request.redirect_uri.clone(),
            created_at: self.ports.clock.now(),
            link: request.link.clone(),
            code_verifier,
        };
        self.ports.store.save(&state, &flow, self.ttl).await?;
        let authorization_url =
            client.authorization_url(&state, &pkce_challenge(&flow.code_verifier));
        Ok(StartedFlow {
            authorization_url,
            state,
            flow_binding_token,
        })
    }

    async fn take(
        &self,
        provider: &str,
        state: &str,
        flow_binding: &str,
    ) -> Result<FlowState, SocialFlowError> {
        let flow = self
            .ports
            .store
            .consume(state)
            .await?
            .ok_or(SocialFlowError::InvalidState)?;
        if flow.provider.as_str() != provider {
            return Err(SocialFlowError::ProviderMismatch);
        }
        if !self
            .ports
            .hash
            .matches(flow_binding, &flow.flow_binding_hash)
        {
            return Err(SocialFlowError::InvalidState);
        }
        Ok(flow)
    }
}

/// The S256 challenge of a verifier: the unpadded URL-safe base64 of its SHA-256.
#[must_use]
pub fn pkce_challenge(code_verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(code_verifier.as_bytes()))
}

#[async_trait]
impl SocialFlows for SocialFlowService {
    async fn start(&self, request: &FlowRequest) -> Result<StartedFlow, SocialFlowError> {
        self.begin(request).await
    }

    async fn consume(
        &self,
        provider: &str,
        state: &str,
        flow_binding: &str,
    ) -> Result<FlowState, SocialFlowError> {
        self.take(provider, state, flow_binding).await
    }
}

#[cfg(test)]
mod tests;
