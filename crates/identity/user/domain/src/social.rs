//! Social sign-in: providers, flow state, linked identities and their ports.
//!
//! The module holds the providers, the normalised identity a provider returns, the state of one
//! flow, the identities that link a provider account to a user, and the ports that the
//! infrastructure layer implements.
//!
//! The rules are those of the PHP service: four providers (`github`, `google`, `facebook`,
//! `twitter`), PKCE with S256 for every flow, a random state kept for 600 s and bound to the
//! browser by the `__Host-oauth_flow_binding` cookie, and a provider e-mail that is trusted only when the
//! provider proves it is verified (Facebook never does).

pub mod error;
pub mod events;
pub mod flow;
pub mod identity;
pub mod profile;
pub mod provider;
pub mod providers;

pub use error::SocialFlowError;
pub use events::{EventsFailed, SocialEventSink};
pub use flow::{
    FLOW_BINDING_COOKIE, FLOW_COOKIE_PATH, FlowRequest, FlowState, FlowStateStore, LinkContext,
    STATE_TTL, SocialFlows, StartedFlow,
};
pub use identity::{
    LinkGuard, SocialIdentity, SocialIdentityError, SocialIdentityRepository,
    SocialUnlinkRepository, UnlinkedSocialIdentity,
};
pub use profile::SocialProfile;
pub use provider::SocialProvider;
pub use providers::{SocialProviderClient, SocialProviders};
