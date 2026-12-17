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
        oauth(),
    ];

    for area in areas {
        let (_router, document) = area.split_for_parts();
        assert!(document.paths.paths.is_empty());
    }
}

#[test]
fn the_users_area_holds_the_two_read_operations() {
    for area in [users(), routes()] {
        let (_router, document) = area.split_for_parts();
        let mut paths: Vec<&str> = document.paths.paths.keys().map(String::as_str).collect();
        paths.sort_unstable();

        assert_eq!(paths, ["/users", "/users/{id}"]);
    }
}
