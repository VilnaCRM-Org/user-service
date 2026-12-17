use super::{auth, avatars, oauth, passkeys, profile, reset, routes, social, two_factor, users};

#[test]
fn every_area_but_the_filled_ones_is_empty_until_its_story_fills_it() {
    let areas = [two_factor(), profile(), reset(), passkeys(), social()];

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
fn the_users_area_holds_the_two_read_operations() {
    assert_eq!(paths_of(users()), ["/users", "/users/{id}"]);
}

#[test]
fn the_auth_area_holds_the_sign_in() {
    assert_eq!(paths_of(auth()), ["/signin"]);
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
            "/avatars/{key}",
            "/oauth/token",
            "/signin",
            "/users",
            "/users/{id}",
            "/users/{id}/avatar"
        ]
    );
}
