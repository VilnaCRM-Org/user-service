use test_support::users::{InMemoryUsers, record};
use user_domain::user::UserRepository as _;

use super::RequestUser;

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";

async fn user() -> user_domain::user::User {
    InMemoryUsers::new()
        .with(record(OWNER, "owner@example.com"))
        .find_by_id(OWNER)
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn the_account_is_visible_for_its_subject_inside_the_scope_only() {
    assert!(RequestUser::loaded_for(OWNER).is_none());

    let inside = RequestUser::new(OWNER, user().await)
        .scope(async { RequestUser::loaded_for(OWNER).map(|user| user.email().to_owned()) })
        .await;

    assert_eq!(inside.as_deref(), Some("owner@example.com"));
    assert!(RequestUser::loaded_for(OWNER).is_none());
}

#[tokio::test]
async fn another_subject_finds_nothing() {
    let inside = RequestUser::new(OWNER, user().await)
        .scope(async { RequestUser::loaded_for("someone-else").is_none() })
        .await;

    assert!(inside);
}
