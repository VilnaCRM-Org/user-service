use super::{auth, avatars, oauth, passkeys, profile, reset, routes, social, two_factor, users};

#[test]
fn every_area_but_the_filled_ones_is_empty_until_its_story_fills_it() {
    let areas = [
        auth(),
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

#[test]
fn the_oauth_area_serves_the_token_endpoint() {
    let (_router, document) = oauth().split_for_parts();

    assert_eq!(
        document.paths.paths.keys().collect::<Vec<_>>(),
        ["/oauth/token"]
    );
}

#[test]
fn the_merged_routes_hold_the_token_endpoint_and_the_user_reads() {
    let (_router, document) = routes().split_for_parts();
    let mut paths: Vec<&str> = document.paths.paths.keys().map(String::as_str).collect();
    paths.sort_unstable();

    assert_eq!(paths, ["/oauth/token", "/users", "/users/{id}"]);
}

#[test]
fn the_users_area_holds_the_two_read_operations() {
    let (_router, document) = users().split_for_parts();
    let mut paths: Vec<&str> = document.paths.paths.keys().map(String::as_str).collect();
    paths.sort_unstable();

    assert_eq!(paths, ["/users", "/users/{id}"]);
}
