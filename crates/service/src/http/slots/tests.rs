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
        oauth(),
        routes(),
    ];

    for area in areas {
        let (_router, document) = area.split_for_parts();
        assert!(document.paths.paths.is_empty());
    }
}
