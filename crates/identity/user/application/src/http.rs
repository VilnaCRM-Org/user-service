//! The REST adapters of the user context: one module per operation, and the router that serves
//! them.

pub mod caller;
pub mod complete_two_factor;
pub mod confirm_two_factor;
pub mod confirm_user;
pub mod create_user;
pub mod create_user_batch;
pub mod delete_user;
pub mod disable_two_factor;
pub mod get_user;
pub mod list_users;
pub mod refresh_token;
pub mod regenerate_recovery_codes;
pub mod replace_user;
pub mod request_password_reset;
pub mod resend_confirmation;
pub mod setup_two_factor;
pub mod sign_in;
pub mod social_link;
pub mod social_sign_in;
pub mod two_factor;
pub mod update_user;

use std::sync::Arc;

use axum::extract::FromRef;
use shared_domain::QueryBus;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use complete_two_factor::CompleteTwoFactorState;
use refresh_token::RefreshTokenState;
use sign_in::SignInState;
use two_factor::TwoFactorState;

/// The routes of the user reads; `S` is the application state that holds the query bus.
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<dyn QueryBus>: FromRef<S>,
{
    OpenApiRouter::new()
        .routes(routes!(list_users::list_users))
        .routes(routes!(get_user::get_user))
}

/// The routes of sign-in; `S` is the application state that holds the [`SignInState`].
pub fn auth_router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    SignInState: FromRef<S>,
{
    OpenApiRouter::new().routes(routes!(sign_in::signin_http))
}

/// The route of the completion of a sign-in with a second factor; `S` is the application state
/// that holds the [`CompleteTwoFactorState`].
pub fn complete_two_factor_router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    CompleteTwoFactorState: FromRef<S>,
{
    OpenApiRouter::new().routes(routes!(complete_two_factor::signin_2fa_http))
}

/// The route of the token refresh; `S` is the application state that holds the
/// [`RefreshTokenState`].
pub fn refresh_token_router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    RefreshTokenState: FromRef<S>,
{
    OpenApiRouter::new().routes(routes!(refresh_token::refresh_token_http))
}

/// The routes of the two-factor setup, confirmation, disabling and recovery codes; `S` is the
/// application state that holds the [`TwoFactorState`].
pub fn two_factor_router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    TwoFactorState: FromRef<S>,
{
    OpenApiRouter::new()
        .routes(routes!(setup_two_factor::setup_two_factor_http))
        .routes(routes!(confirm_two_factor::confirm_two_factor_http))
        .routes(routes!(disable_two_factor::disable_two_factor_http))
        .routes(routes!(
            regenerate_recovery_codes::regenerate_recovery_codes_http
        ))
}

#[cfg(test)]
mod tests;
