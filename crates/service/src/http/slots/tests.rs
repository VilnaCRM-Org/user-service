use super::{auth, avatars, oauth, passkeys, profile, reset, routes, social, two_factor, users};

#[test]
fn every_area_but_the_filled_ones_is_empty_until_its_story_fills_it() {
    let areas = [passkeys(), avatars()];

    for area in areas {
        let (_router, document) = area.split_for_parts();
        assert!(document.paths.paths.is_empty());
    }
}

fn paths_of(area: utoipa_axum::router::OpenApiRouter<crate::http::AppState>) -> Vec<String> {
    let (_router, document) = area.split_for_parts();
    let mut paths: Vec<String> = document.paths.paths.keys().cloned().collect();
    paths.sort_unstable();
    paths
}

#[test]
fn the_oauth_area_serves_the_authorize_and_token_endpoints() {
    assert_eq!(paths_of(oauth()), ["/oauth/authorize", "/oauth/token"]);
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
fn the_auth_area_holds_the_sign_in_and_the_token_refresh() {
    assert_eq!(paths_of(auth()), ["/signin", "/signin/2fa", "/token"]);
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
fn the_reset_area_holds_the_request_for_a_password_reset() {
    assert_eq!(paths_of(reset()), ["/reset-password"]);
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
            "/oauth/authorize",
            "/oauth/token",
            "/reset-password",
            "/signin",
            "/signin/2fa",
            "/social-identities/{provider}/link",
            "/token",
            "/users",
            "/users/batch",
            "/users/confirm",
            "/users/{id}",
            "/users/{id}/resend-confirmation-email"
        ]
    );
}

#[test]
fn the_profile_area_holds_the_patch_and_the_put_of_a_user() {
    assert_eq!(paths_of(profile()), ["/users/{id}"]);
}
