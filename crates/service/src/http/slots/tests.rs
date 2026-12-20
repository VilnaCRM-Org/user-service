use super::{auth, avatars, oauth, passkeys, profile, reset, routes, social, two_factor, users};

fn paths_of(area: utoipa_axum::router::OpenApiRouter<crate::http::AppState>) -> Vec<String> {
    let (_router, document) = area.split_for_parts();
    let mut paths: Vec<String> = document.paths.paths.keys().cloned().collect();
    paths.sort_unstable();
    paths
}

#[test]
fn the_passkeys_area_holds_the_two_steps_of_the_sign_up() {
    assert_eq!(
        paths_of(passkeys())
            .into_iter()
            .filter(|path| path.starts_with("/passkeys/signup"))
            .collect::<Vec<_>>(),
        ["/passkeys/signup/complete", "/passkeys/signup/options"]
    );
}

#[test]
fn the_oauth_area_serves_the_authorize_and_token_endpoints() {
    assert_eq!(paths_of(oauth()), ["/oauth/authorize", "/oauth/token"]);
}

#[test]
fn the_passkeys_area_holds_the_two_steps_of_the_registration_of_a_signed_in_user() {
    let paths = paths_of(passkeys());

    assert!(paths.contains(&"/passkeys/register/complete".to_owned()));
    assert!(paths.contains(&"/passkeys/register/options".to_owned()));
}

#[test]
fn the_users_area_holds_the_reads_the_registrations_the_confirmation_and_the_deletion() {
    assert_eq!(
        paths_of(users()),
        [
            "/users",
            "/users/batch",
            "/users/confirm",
            "/users/{id}",
            "/users/{id}/resend-confirmation-email"
        ]
    );
}

#[test]
fn the_auth_area_holds_the_sign_in_the_token_refresh_and_the_sign_outs() {
    assert_eq!(
        paths_of(auth()),
        [
            "/signin",
            "/signin/2fa",
            "/signout",
            "/signout/all",
            "/token"
        ]
    );
}

#[test]
fn the_social_area_holds_the_initiation_and_the_callback() {
    assert_eq!(
        paths_of(social()),
        [
            "/auth/social/{provider}",
            "/auth/social/{provider}/callback",
            "/social-identities/{provider}/link"
        ]
    );
}

#[test]
fn the_two_factor_area_holds_the_four_operations() {
    assert_eq!(
        paths_of(two_factor()),
        [
            "/2fa/confirm",
            "/2fa/disable",
            "/2fa/recovery-codes",
            "/2fa/setup"
        ]
    );
}

#[test]
fn the_reset_area_holds_the_request_and_the_confirmation_of_a_password_reset() {
    assert_eq!(
        paths_of(reset()),
        ["/reset-password", "/reset-password/confirm"]
    );
}

#[test]
fn the_avatars_area_holds_the_upload_the_removal_and_the_serving() {
    assert_eq!(
        paths_of(avatars()),
        ["/avatars/{key}", "/users/{id}/avatar"]
    );
}

#[test]
fn the_merged_routes_hold_every_filled_area() {
    assert_eq!(
        paths_of(routes()),
        [
            "/2fa/confirm",
            "/2fa/disable",
            "/2fa/recovery-codes",
            "/2fa/setup",
            "/auth/social/{provider}",
            "/auth/social/{provider}/callback",
            "/avatars/{key}",
            "/oauth/authorize",
            "/oauth/token",
            "/passkeys",
            "/passkeys/register/complete",
            "/passkeys/register/options",
            "/passkeys/signin/complete",
            "/passkeys/signin/options",
            "/passkeys/signup/complete",
            "/passkeys/signup/options",
            "/passkeys/{id}",
            "/reset-password",
            "/reset-password/confirm",
            "/signin",
            "/signin/2fa",
            "/signout",
            "/signout/all",
            "/social-identities/{provider}/link",
            "/token",
            "/users",
            "/users/batch",
            "/users/confirm",
            "/users/{id}",
            "/users/{id}/avatar",
            "/users/{id}/resend-confirmation-email"
        ]
    );
}

#[test]
fn the_profile_area_holds_the_patch_and_the_put_of_a_user() {
    assert_eq!(paths_of(profile()), ["/users/{id}"]);
}

#[test]
fn the_passkeys_area_holds_the_two_steps_of_the_sign_in() {
    assert_eq!(
        paths_of(passkeys())
            .into_iter()
            .filter(|path| path.starts_with("/passkeys/signin"))
            .collect::<Vec<_>>(),
        ["/passkeys/signin/complete", "/passkeys/signin/options"]
    );
}
