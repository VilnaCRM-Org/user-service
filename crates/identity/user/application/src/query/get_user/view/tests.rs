use test_support::users::record;
use user_domain::access_token::{Principal, ROLE_USER};
use user_domain::user::{AvatarKey, User};

use super::{AvatarUrls, UserView};

const ID: &str = "8be90127-9840-4235-a6da-39b8debfb220";
const KEY: &str = "0123456789abcdef0123456789abcdef.webp";

fn owner() -> Principal {
    Principal::new(ID.to_owned(), None, vec![ROLE_USER.to_owned()])
}

#[test]
fn an_avatar_url_is_the_origin_the_prefix_and_the_key() {
    let key = AvatarKey::parse(KEY).unwrap();

    assert_eq!(
        AvatarUrls::new("https://cdn.example.com/", "").url(&key),
        format!("https://cdn.example.com/{KEY}")
    );
    assert_eq!(
        AvatarUrls::new("https://cdn.example.com", "/avatars/").url(&key),
        format!("https://cdn.example.com/avatars/{KEY}")
    );
}

#[test]
fn the_owner_sees_the_two_factor_state_and_everybody_else_does_not() {
    let mut stored = record(ID, "a@example.com");
    stored.two_factor_enabled = true;
    let user = User::restore(stored);
    let avatars = AvatarUrls::new("https://cdn.example.com", "");

    let own = UserView::of(&user, Some(&owner()), &avatars);
    let anonymous = UserView::of(&user, None, &avatars);

    assert_eq!(own.two_factor_enabled, Some(true));
    assert_eq!(anonymous.two_factor_enabled, None);
}

#[test]
fn the_view_carries_the_output_fields() {
    let mut stored = record(ID, "a@example.com");
    stored.confirmed = false;
    stored.has_password = None;
    stored.pending_email = Some("b@example.com".to_owned());
    stored.avatar_key = Some(AvatarKey::parse(KEY).unwrap());
    let user = User::restore(stored);

    let view = UserView::of(&user, None, &AvatarUrls::new("https://cdn.example.com", ""));

    assert_eq!(
        view,
        UserView {
            id: ID.to_owned(),
            email: "a@example.com".to_owned(),
            initials: "AB".to_owned(),
            confirmed: false,
            has_password: true,
            pending_email: Some("b@example.com".to_owned()),
            two_factor_enabled: None,
            avatar_url: Some(format!("https://cdn.example.com/{KEY}")),
        }
    );
}

#[test]
fn a_user_without_an_avatar_has_no_url() {
    let user = User::restore(record(ID, "a@example.com"));

    let view = UserView::of(&user, None, &AvatarUrls::new("https://cdn.example.com", ""));

    assert_eq!(view.avatar_url, None);
}
