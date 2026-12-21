//! Social sign-in adapters: provider clients, flow state and the flow service.
//!
//! The provider clients speak HTTP (the `oauth2` crate as a client only, `reqwest` with rustls as
//! its transport), the flow state lives in the key-value store, and the flow service starts a flow
//! and consumes its state.
//!
//! The behaviour is that of the PHP service: the endpoints, the scopes, the parameters of the
//! authorization URL, the state keys and the timeouts. Every call to a provider has the connect
//! and total timeouts and the retry rule of `OAUTH_PROVIDER_HTTP_*`.

mod account;
pub mod client;
pub mod flow;
pub mod http;
pub mod settings;
pub mod state;
pub mod urls;

pub use client::{InvalidProviderSettings, OAuthProviderClient, ProviderCredentials};
pub use flow::{SocialFlowPorts, SocialFlowService, pkce_challenge};
pub use http::{HttpBudget, ProviderHttp, ProviderHttpError};
pub use settings::SocialSettings;
pub use state::KeyValueFlowStateStore;
pub use urls::ProviderUrls;
