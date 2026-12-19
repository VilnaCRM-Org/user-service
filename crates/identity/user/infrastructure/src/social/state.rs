//! The state of the flows in the key-value store (Valkey).
//!
//! The key is `oauth_state:<state>`, as in the PHP service, and the value is the JSON document the
//! PHP serializer writes (`provider`, `codeVerifier`, `flowBindingHash`, `redirectUri`,
//! `createdAt`, `linkUserId`, `linkSessionId`), so a flow that started on one implementation can
//! finish on the other. A state is consumed by one atomic read-and-delete. A store that cannot
//! answer fails the flow closed.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use shared_domain::port::kv::{KeyValueError, KeyValueStore};
use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, format_description};
use user_domain::social::{
    FlowState, FlowStateStore, LinkContext, SocialFlowError, SocialProvider,
};

/// The prefix of the key of a state.
pub const KEY_PREFIX: &str = "oauth_state:";

/// The key of `state`.
#[must_use]
pub fn key(state: &str) -> String {
    format!("{KEY_PREFIX}{state}")
}

/// The stored document.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Document {
    provider: String,
    code_verifier: String,
    flow_binding_hash: String,
    redirect_uri: String,
    created_at: String,
    #[serde(default)]
    link_user_id: Option<String>,
    #[serde(default)]
    link_session_id: Option<String>,
}

impl Document {
    /// The document of `flow`; `None` when the creation time cannot be written.
    fn of(flow: &FlowState) -> Option<Self> {
        let (link_user_id, link_session_id) = flow.link.as_ref().map_or((None, None), |link| {
            (Some(link.user_id.clone()), Some(link.session_id.clone()))
        });
        Some(Self {
            provider: flow.provider.as_str().to_owned(),
            code_verifier: flow.code_verifier.clone(),
            flow_binding_hash: flow.flow_binding_hash.clone(),
            redirect_uri: flow.redirect_uri.clone(),
            created_at: written(flow.created_at)?,
            link_user_id,
            link_session_id,
        })
    }

    /// The flow of the document; `None` for a document that breaks a rule of the state: an unknown
    /// provider, a creation time that is no date, or a link that names only one of user and session.
    fn into_flow(self) -> Option<FlowState> {
        let created_at = OffsetDateTime::parse(&self.created_at, &Rfc3339).ok()?;
        let link = match (self.link_user_id, self.link_session_id) {
            (None, None) => None,
            (Some(user_id), Some(session_id)) => Some(LinkContext {
                user_id,
                session_id,
            }),
            _ => return None,
        };
        Some(FlowState {
            provider: SocialProvider::parse(&self.provider)?,
            code_verifier: self.code_verifier,
            flow_binding_hash: self.flow_binding_hash,
            redirect_uri: self.redirect_uri,
            created_at: SystemTime::from(created_at),
            link,
        })
    }
}

/// `2026-12-17T10:00:00+00:00`: the form of the PHP serializer, in UTC.
fn written(time: SystemTime) -> Option<String> {
    let format = format_description::parse_borrowed::<2>(
        "[year]-[month]-[day]T[hour]:[minute]:[second]+00:00",
    )
    .ok()?;
    let since_epoch = time.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    OffsetDateTime::UNIX_EPOCH
        .checked_add(time::Duration::try_from(since_epoch).ok()?)?
        .format(&format)
        .ok()
}

/// The states of the flows over a key-value store.
#[derive(Debug, Clone)]
pub struct KeyValueFlowStateStore {
    store: Arc<dyn KeyValueStore>,
}

impl KeyValueFlowStateStore {
    /// The store over `store`.
    #[must_use]
    pub fn new(store: Arc<dyn KeyValueStore>) -> Self {
        Self { store }
    }

    async fn put(
        &self,
        state: &str,
        flow: &FlowState,
        ttl: Duration,
    ) -> Result<(), SocialFlowError> {
        let json = Document::of(flow)
            .and_then(|document| serde_json::to_string(&document).ok())
            .ok_or(SocialFlowError::InvalidState)?;
        self.store
            .set(&key(state), &json, ttl)
            .await
            .map_err(unavailable)
    }

    async fn take(&self, state: &str) -> Result<Option<FlowState>, SocialFlowError> {
        let Some(raw) = self
            .store
            .get_and_delete(&key(state))
            .await
            .map_err(unavailable)?
        else {
            return Ok(None);
        };
        serde_json::from_str::<Document>(&raw)
            .ok()
            .and_then(Document::into_flow)
            .map(Some)
            .ok_or(SocialFlowError::InvalidState)
    }
}

const fn unavailable(error: KeyValueError) -> SocialFlowError {
    let KeyValueError::Unavailable { retry_after } = error;
    SocialFlowError::StateStoreUnavailable { retry_after }
}

#[async_trait]
impl FlowStateStore for KeyValueFlowStateStore {
    async fn save(
        &self,
        state: &str,
        flow: &FlowState,
        ttl: Duration,
    ) -> Result<(), SocialFlowError> {
        self.put(state, flow, ttl).await
    }

    async fn consume(&self, state: &str) -> Result<Option<FlowState>, SocialFlowError> {
        self.take(state).await
    }
}

#[cfg(test)]
mod tests;
