//! One set of routes per feature area, merged into the REST router.
//!
//! A feature story fills the function of its area with its routes and leaves the other areas as
//! they are. Every function returns a router without state; the state is supplied once, by the
//! router assembly.

use user_application::http as user_http;
use user_application::http::confirm_password_reset;
use user_application::http::create_user;
use user_application::http::delete_user;
use user_application::http::passkey_registration;
use user_application::http::passkey_sign_up;
use user_application::http::request_password_reset;
use utoipa_axum::router::OpenApiRouter;

use crate::http::AppState;

/// Routes of sign-in, token refresh and sign-out.
#[must_use]
pub fn auth() -> OpenApiRouter<AppState> {
    user_application::http::auth_router()
}

/// Routes of registration, confirmation, reads and deletion of users.
#[must_use]
pub fn users() -> OpenApiRouter<AppState> {
    user_http::router()
        .merge(create_user::router())
        .merge(delete_user::router())
}

/// Routes of two-factor authentication.
#[must_use]
pub fn two_factor() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
}

/// Routes of profile and e-mail changes.
#[must_use]
pub fn profile() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
}

/// Routes of password reset.
#[must_use]
pub fn reset() -> OpenApiRouter<AppState> {
    request_password_reset::router().merge(confirm_password_reset::router())
}

/// Routes of passkeys.
#[must_use]
pub fn passkeys() -> OpenApiRouter<AppState> {
    passkey_sign_up::router().merge(passkey_registration::router())
}

/// Routes of social sign-in and identity linking.
#[must_use]
pub fn social() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
}

/// Routes of avatars.
#[must_use]
pub fn avatars() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
}

/// Routes of the OAuth 2 authorization server.
#[must_use]
pub fn oauth() -> OpenApiRouter<AppState> {
    oauth_application::http::router()
}

/// The routes of every area, merged.
#[must_use]
pub fn routes() -> OpenApiRouter<AppState> {
    [
        auth(),
        users(),
        two_factor(),
        profile(),
        reset(),
        passkeys(),
        social(),
        avatars(),
        oauth(),
    ]
    .into_iter()
    .fold(OpenApiRouter::new(), OpenApiRouter::merge)
}

#[cfg(test)]
mod tests;
