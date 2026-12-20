//! The REST adapters of the user context: one module per operation, and the router that serves
//! them.

pub mod caller;
pub mod complete_two_factor;
pub mod confirm_password_reset;
pub mod confirm_two_factor;
pub mod confirm_user;
pub mod create_user;
pub mod create_user_batch;
pub mod delete_user;
pub mod disable_two_factor;
pub mod get_user;
pub mod list_users;
pub mod passkey_management;
pub mod passkey_registration;
pub mod passkey_sign_in;
pub mod passkey_sign_up;
pub mod refresh_token;
pub mod regenerate_recovery_codes;
pub mod remove_avatar;
pub mod replace_user;
pub mod request_password_reset;
pub mod resend_confirmation;
pub mod serve_avatar;
pub mod setup_two_factor;
pub mod sign_in;
pub mod sign_out;
pub mod sign_out_all;
pub mod social_link;
pub mod social_problem;
pub mod social_sign_in;
pub mod step_up_body;
pub mod two_factor;
pub mod update_user;
pub mod upload_avatar;

use std::sync::Arc;

use axum::extract::FromRef;
use shared_domain::QueryBus;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use complete_two_factor::CompleteTwoFactorState;
use refresh_token::RefreshTokenState;
use sign_in::SignInState;
use sign_out::SignOutState;
use sign_out_all::SignOutAllState;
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
    let router = OpenApiRouter::new()
        .routes(routes!(setup_two_factor::setup_two_factor_http))
        .routes(routes!(confirm_two_factor::confirm_two_factor_http))
        .routes(routes!(disable_two_factor::disable_two_factor_http))
        .routes(routes!(
            regenerate_recovery_codes::regenerate_recovery_codes_http
        ));
    optional_bodies(router, &["/2fa/setup", "/2fa/recovery-codes"])
}

/// The routes of the sign-out of one session and of every session; `S` is the application state
/// that holds the [`SignOutState`] and the [`SignOutAllState`].
pub fn sign_out_router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    SignOutState: FromRef<S>,
    SignOutAllState: FromRef<S>,
{
    let router = OpenApiRouter::new()
        .routes(routes!(sign_out::signout_http))
        .routes(routes!(sign_out_all::signout_all_http));
    optional_bodies(router, &["/signout", "/signout/all"])
}

/// Marks the request body of the `POST` and `DELETE` operations at `paths` as optional.
///
/// The operations answer a request without a body, so the contract says `required: false`. The
/// body is documented as the schema alone, without a `null` branch (a literal `null` is a 400);
/// the `Option<T>` that utoipa reads as "optional" would add `oneOf: [schema, null]`.
fn optional_bodies<S>(mut router: OpenApiRouter<S>, paths: &[&str]) -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
{
    router
        .get_openapi_mut()
        .paths
        .paths
        .iter_mut()
        .filter(|(path, _)| paths.contains(&path.as_str()))
        .flat_map(|(_, item)| item.post.as_mut().into_iter().chain(item.delete.as_mut()))
        .filter_map(|operation| operation.request_body.as_mut())
        .for_each(|body| {
            if let utoipa::openapi::RefOr::T(inline) = body {
                inline.required = None;
            }
        });
    router
}

#[cfg(test)]
mod tests;
