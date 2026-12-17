use super::{auth, avatars, oauth, passkeys, profile, reset, routes, social, two_factor, users};

#[test]
fn every_area_but_the_filled_ones_is_empty_until_its_story_fills_it() {
    let areas = [
        two_factor(),
        profile(),
        reset(),
        passkeys(),
        social(),
        avatars(),
    ];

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
fn the_oauth_area_serves_the_token_endpoint() {
    assert_eq!(paths_of(oauth()), ["/oauth/token"]);
}

#[test]
fn the_users_area_holds_the_reads_the_registration_and_the_confirmation() {
    assert_eq!(
        paths_of(users()),
        [
            "/users",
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
        ["/signin", "/signout", "/signout/all", "/token"]
    );
}

#[test]
fn the_merged_routes_hold_every_filled_area() {
    assert_eq!(
        paths_of(routes()),
        [
            "/oauth/token",
            "/signin",
            "/signout",
            "/signout/all",
            "/token",
            "/users",
            "/users/confirm",
            "/users/{id}",
            "/users/{id}/resend-confirmation-email"
        ]
    );
}
