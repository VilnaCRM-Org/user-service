use super::{auth, avatars, oauth, passkeys, profile, reset, routes, social, two_factor, users};

#[test]
fn every_area_is_empty_until_its_story_fills_it() {
    let areas = [
        auth(),
        users(),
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
fn the_merged_routes_hold_the_token_endpoint_and_nothing_else() {
    let (_router, document) = routes().split_for_parts();

    assert_eq!(
        document.paths.paths.keys().collect::<Vec<_>>(),
        ["/oauth/token"]
    );
}
