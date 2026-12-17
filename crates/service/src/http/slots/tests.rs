use super::{auth, avatars, oauth, passkeys, profile, reset, routes, social, two_factor, users};

#[test]
fn every_area_but_the_filled_ones_is_empty_until_its_story_fills_it() {
    let areas = [two_factor(), profile(), social(), avatars()];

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
fn the_passkeys_area_holds_the_two_steps_of_the_registration_of_a_signed_in_user() {
    let paths = paths_of(passkeys());

    assert!(paths.contains(&"/passkeys/register/complete".to_owned()));
    assert!(paths.contains(&"/passkeys/register/options".to_owned()));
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
fn the_reset_area_holds_the_request_and_the_confirmation_of_a_password_reset() {
    assert_eq!(
        paths_of(reset()),
        ["/reset-password", "/reset-password/confirm"]
    );
}

#[test]
fn the_merged_routes_hold_every_filled_area() {
    assert_eq!(
        paths_of(routes()),
        [
            "/oauth/token",
            "/passkeys/register/complete",
            "/passkeys/register/options",
            "/passkeys/signup/complete",
            "/passkeys/signup/options",
            "/reset-password",
            "/reset-password/confirm",
            "/signin",
            "/users",
            "/users/{id}"
        ]
    );
}
