use std::sync::Arc;

use serde_json::json;
use shared_application::consumer::{HandlerError, MessageHandler as _};
use test_support::object_store::FakeObjectStore;

use super::AvatarCleanup;
use crate::subscriber::testing::{AVATAR, USER, message};

fn deleted(avatar: &serde_json::Value) -> shared_application::consumer::ConsumedMessage {
    message(
        AvatarCleanup::event_type(),
        &json!({ "userId": USER, "avatarKey": avatar }),
    )
}

fn store() -> Arc<FakeObjectStore> {
    let store = Arc::new(FakeObjectStore::new());
    store
        .put_now(AVATAR, b"image".to_vec(), "image/webp")
        .unwrap();
    store
}

#[test]
fn it_listens_to_the_deletion_of_a_user() {
    assert_eq!(AvatarCleanup::event_type(), "user.deleted");
}

#[tokio::test]
async fn the_object_of_the_deleted_user_is_removed() {
    let store = store();

    AvatarCleanup::new(Arc::<FakeObjectStore>::clone(&store))
        .handle(&deleted(&json!(AVATAR)))
        .await
        .unwrap();

    assert_eq!(store.get_now(AVATAR).unwrap(), None);
}

#[tokio::test]
async fn a_second_run_for_the_same_message_changes_nothing() {
    let store = store();
    let subscriber = AvatarCleanup::new(Arc::<FakeObjectStore>::clone(&store));

    subscriber.handle(&deleted(&json!(AVATAR))).await.unwrap();
    subscriber.handle(&deleted(&json!(AVATAR))).await.unwrap();

    assert_eq!(store.get_now(AVATAR).unwrap(), None);
}

#[tokio::test]
async fn an_account_without_an_avatar_leaves_the_store_alone() {
    let store = store();
    let subscriber = AvatarCleanup::new(Arc::<FakeObjectStore>::clone(&store));

    subscriber.handle(&deleted(&json!(null))).await.unwrap();
    subscriber
        .handle(&message("user.deleted", &json!({ "userId": USER })))
        .await
        .unwrap();

    assert!(store.get_now(AVATAR).unwrap().is_some());
}

#[tokio::test]
async fn a_key_that_is_not_an_avatar_key_is_a_permanent_failure_and_touches_nothing() {
    let store = store();

    let outcome = AvatarCleanup::new(Arc::<FakeObjectStore>::clone(&store))
        .handle(&deleted(&json!("../../etc/passwd")))
        .await;

    assert!(matches!(outcome, Err(HandlerError::Permanent(_))));
    assert!(store.get_now(AVATAR).unwrap().is_some());
}

#[tokio::test]
async fn an_unavailable_store_is_a_transient_failure() {
    let outcome = AvatarCleanup::new(Arc::new(FakeObjectStore::failing()))
        .handle(&deleted(&json!(AVATAR)))
        .await;

    assert!(matches!(outcome, Err(HandlerError::Transient(_))));
}
