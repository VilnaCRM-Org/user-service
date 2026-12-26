use std::sync::Arc;

use crate::audit::doubles::assert_refused;
use crate::command::sign_in::doubles::RecordedAudit;
use crate::command::two_factor::doubles::CLIENT;
use crate::step_up::doubles::{signed_in, signed_out};
use shared_domain::{Command as _, CommandHandler as _};
use test_support::log::LogRecorder;
use test_support::object_store::FakeObjectStore;
use test_support::users::{InMemoryUsers, record};
use user_domain::access_token::{Principal, ROLE_USER};
use user_domain::user::{AvatarKey, UserRepository as _};

use super::{RemoveAvatar, RemoveAvatarError, RemoveAvatarHandler, RemoveAvatarPorts};

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";
const OTHER: &str = "8be90127-9840-4235-a6da-39b8debfb221";
const BARE: &str = "8be90127-9840-4235-a6da-39b8debfb223";
const MISSING: &str = "8be90127-9840-4235-a6da-39b8debfb222";
const KEY: &str = "0123456789abcdef0123456789abcdef.webp";

fn users() -> Arc<InMemoryUsers> {
    let mut owner = record(OWNER, "owner@example.com");
    owner.avatar_key = Some(AvatarKey::parse(KEY).unwrap());
    Arc::new(
        InMemoryUsers::new()
            .with(owner)
            .with(record(OTHER, "other@example.com"))
            .with(record(BARE, "bare@example.com")),
    )
}

fn store() -> Arc<FakeObjectStore> {
    let store = Arc::new(FakeObjectStore::new());
    store.put_now(KEY, b"image".to_vec(), "image/webp").unwrap();
    store
}

fn handler(users: Arc<InMemoryUsers>, store: &Arc<FakeObjectStore>) -> RemoveAvatarHandler {
    RemoveAvatarHandler::new(RemoveAvatarPorts {
        audit: Arc::new(RecordedAudit::default()),
        users,
        store: Arc::<FakeObjectStore>::clone(store),
        session: signed_in(),
    })
}

fn caller(subject: &str) -> Principal {
    Principal::new(
        subject.to_owned(),
        Some("session".to_owned()),
        vec![ROLE_USER.to_owned()],
    )
}

fn command(id: &str, caller: Option<Principal>) -> RemoveAvatar {
    RemoveAvatar {
        id: id.to_owned(),
        caller,
        client_address: CLIENT.to_owned(),
    }
}

#[test]
fn the_command_has_its_bus_name() {
    assert_eq!(RemoveAvatar::NAME, "RemoveAvatar");
}

#[tokio::test]
async fn the_owner_clears_the_key_and_the_object_is_deleted() {
    let users = users();
    let store = store();
    handler(Arc::clone(&users), &store)
        .handle(command(OWNER, Some(caller(OWNER))))
        .await
        .unwrap();
    let saved = users.find_by_id(OWNER).await.unwrap().unwrap();
    assert!(saved.avatar_key().is_none());
    assert_eq!(store.keys().unwrap(), Vec::<String>::new());
}

#[tokio::test]
async fn removing_a_missing_avatar_changes_nothing() {
    let users = users();
    let store = store();
    handler(users, &store)
        .handle(command(BARE, Some(caller(BARE))))
        .await
        .unwrap();
    assert_eq!(store.keys().unwrap(), vec![KEY.to_owned()]);
}

#[tokio::test]
async fn a_failed_delete_is_logged_and_the_request_succeeds() {
    let users = users();
    let store = Arc::new(FakeObjectStore::failing());
    let (log, _guard) = LogRecorder::install();
    handler(Arc::clone(&users), &store)
        .handle(command(OWNER, Some(caller(OWNER))))
        .await
        .unwrap();
    assert_eq!(log.lines().len(), 1);
    assert!(
        users
            .find_by_id(OWNER)
            .await
            .unwrap()
            .unwrap()
            .avatar_key()
            .is_none()
    );
}

#[tokio::test]
async fn access_rules_and_missing_users_are_answered_before_anything_changes() {
    let store = store();
    let handler = handler(users(), &store);
    assert!(matches!(
        handler.handle(command(MISSING, Some(caller(OWNER)))).await,
        Err(RemoveAvatarError::NotFound)
    ));
    assert!(matches!(
        handler.handle(command(OWNER, Some(caller(OTHER)))).await,
        Err(RemoveAvatarError::Forbidden)
    ));
    assert!(matches!(
        handler.handle(command(OWNER, None)).await,
        Err(RemoveAvatarError::Forbidden)
    ));
    assert_eq!(store.keys().unwrap(), vec![KEY.to_owned()]);
}

#[tokio::test]
async fn a_user_store_that_fails_is_unavailable() {
    let store = store();
    let handler = handler(Arc::new(InMemoryUsers::failing()), &store);
    assert!(matches!(
        handler.handle(command(OWNER, Some(caller(OWNER)))).await,
        Err(RemoveAvatarError::Users(_))
    ));
}

#[tokio::test]
async fn a_session_that_ended_or_cannot_be_read_removes_nothing() {
    for session_fails in [false, true] {
        let store = store();
        let audit = Arc::new(RecordedAudit::default());
        let handler = RemoveAvatarHandler::new(RemoveAvatarPorts {
            audit: Arc::<RecordedAudit>::clone(&audit),
            users: users(),
            store: Arc::<FakeObjectStore>::clone(&store),
            session: signed_out(session_fails),
        });

        let refused = handler.handle(command(OWNER, Some(caller(OWNER)))).await;

        assert_eq!(
            matches!(refused, Err(RemoveAvatarError::Sessions(_))),
            session_fails
        );
        assert_eq!(
            matches!(refused, Err(RemoveAvatarError::Unauthenticated)),
            !session_fails
        );
        assert_eq!(store.keys().unwrap(), vec![KEY.to_owned()]);
        if session_fails {
            assert_eq!(audit.events(), []);
        } else {
            assert_refused(&audit, "unauthenticated");
        }
    }
}
