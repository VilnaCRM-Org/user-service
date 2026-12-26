//! HTTP assembly of the service: the application state, the router and the middleware stack.

use axum::extract::FromRef;
use health_check_application::HealthCheckState;
use oauth_application::http::OAuthState;
use shared_domain::{AuditLog, CommandBus, Metrics, QueryBus, Translator, UuidGenerator};
use std::sync::Arc;
use user_application::http::complete_two_factor::CompleteTwoFactorState;
use user_application::http::create_user_batch::BatchState;
use user_application::http::passkey_management::PasskeyManagementState;
use user_application::http::passkey_registration::PasskeyRegistrationState;
use user_application::http::passkey_sign_in::PasskeySignInState;
use user_application::http::passkey_sign_up::PasskeySignUpState;
use user_application::http::refresh_token::RefreshTokenState;
use user_application::http::sign_in::SignInState;
use user_application::http::sign_out::SignOutState;
use user_application::http::sign_out_all::SignOutAllState;
use user_application::http::social_sign_in::SocialSignInState;
use user_application::http::two_factor::TwoFactorState;
use user_domain::access_token::AccessTokenVerifier;

pub mod auth;
pub mod client_address;
pub mod cors;
pub mod docs;
pub mod headers;
pub mod passkey_gate;
mod password_cap;
pub mod ping;
pub mod pipeline;
pub mod rate_limit;
pub mod request_id;
pub mod router;
pub mod session_gate;
pub mod slots;
pub mod trace;
pub mod version;

/// The state of the whole application: one field per bounded context, each extracted with
/// [`FromRef`] by the handlers of that context.
#[derive(Debug, Clone, FromRef)]
pub struct AppState {
    /// State of the health-check routes.
    pub health_check: HealthCheckState,
    /// State of the OAuth server routes.
    pub oauth: OAuthState,
    /// Where the handlers record the metrics of the catalogue.
    pub metrics: Arc<dyn Metrics>,
    /// The `auth_audit` channel.
    pub audit: Arc<dyn AuditLog>,
    /// The message catalogue, for the text of problems and GraphQL errors.
    pub translator: Arc<dyn Translator>,
    /// Verifies the access token of every request.
    pub verifier: Arc<dyn AccessTokenVerifier>,
    /// Refuses a token whose session is revoked or ended.
    pub session_gate: session_gate::SessionGate,
    /// The in-app rate limiters; `None` leaves every request unlimited (tests).
    pub rate_limit: Option<rate_limit::RateLimitState>,
    /// The query bus of the read handlers.
    pub queries: Arc<dyn QueryBus>,
    /// The command bus of the write handlers.
    pub commands: Arc<dyn CommandBus>,
    /// Source of the identifiers of new resources.
    pub uuid_generator: Arc<dyn UuidGenerator>,
    /// The state of the sign-in route.
    pub sign_in: SignInState,
    /// The state of the passkey sign-in routes.
    pub passkey_sign_in: PasskeySignInState,
    /// The state of the route that completes a sign-in with a second factor.
    pub complete_two_factor: CompleteTwoFactorState,
    /// The state of the token-refresh route.
    pub refresh_token: RefreshTokenState,
    /// The state of the two-factor routes.
    pub two_factor: TwoFactorState,
    /// The state of the social sign-in routes.
    pub social_sign_in: SocialSignInState,
    /// The state of the batch registration route.
    pub user_batch: BatchState,
    /// The state of the sign-out route.
    pub sign_out: SignOutState,
    /// The state of the sign-out-of-every-session route.
    pub sign_out_all: SignOutAllState,
    /// The state of the passkey sign-up routes.
    pub passkey_sign_up: PasskeySignUpState,
    /// The state of the passkey registration routes.
    pub passkey_registration: PasskeyRegistrationState,
    /// The state of the passkey list and removal routes.
    pub passkey_management: PasskeyManagementState,
}
