use std::sync::Arc;

use shared_domain::{Query as _, QueryHandler as _};
use test_support::object_store::FakeObjectStore;
use user_domain::user::AvatarKey;

use super::{AvatarImage, ServeAvatar, ServeAvatarError, ServeAvatarHandler};

const KEY: &str = "0123456789abcdef0123456789abcdef.webp";

fn query() -> ServeAvatar {
    ServeAvatar {
        key: AvatarKey::parse(KEY).unwrap(),
    }
}

fn store() -> Arc<FakeObjectStore> {
    let store = Arc::new(FakeObjectStore::new());
    store.put_now(KEY, b"image".to_vec(), "image/webp").unwrap();
    store
}

#[test]
fn the_query_has_its_bus_name() {
    assert_eq!(ServeAvatar::NAME, "ServeAvatar");
}

#[tokio::test]
async fn the_local_driver_serves_the_stored_bytes() {
    let handler = ServeAvatarHandler::new(store(), true);
    assert_eq!(
        handler.handle(query()).await.unwrap(),
        AvatarImage(b"image".to_vec())
    );
}

#[tokio::test]
async fn an_unknown_key_is_not_found() {
    let handler = ServeAvatarHandler::new(Arc::new(FakeObjectStore::new()), true);
    assert!(matches!(
        handler.handle(query()).await,
        Err(ServeAvatarError::NotFound)
    ));
}

#[tokio::test]
async fn the_s3_driver_never_serves_and_never_reads_the_bucket() {
    let handler = ServeAvatarHandler::new(Arc::new(FakeObjectStore::failing()), false);
    assert!(matches!(
        handler.handle(query()).await,
        Err(ServeAvatarError::NotFound)
    ));
}

#[tokio::test]
async fn a_failing_store_is_unavailable() {
    let handler = ServeAvatarHandler::new(Arc::new(FakeObjectStore::failing()), true);
    assert!(matches!(
        handler.handle(query()).await,
        Err(ServeAvatarError::Unavailable(_))
    ));
}
