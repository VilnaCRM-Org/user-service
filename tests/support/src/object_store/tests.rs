use std::sync::Arc;

use shared_domain::port::storage::ObjectStore;

use super::{FakeObjectStore, StoredObject, Unavailable};
use crate::block_on;

#[test]
fn an_object_is_read_back_with_its_content_type() {
    let store = FakeObjectStore::new();

    store
        .put_now("avatars/a.webp", vec![1, 2, 3], "image/webp")
        .unwrap();

    assert_eq!(
        store.get_now("avatars/a.webp").unwrap(),
        Some(StoredObject {
            bytes: vec![1, 2, 3],
            content_type: "image/webp".to_owned()
        })
    );
    assert_eq!(store.get_now("missing").unwrap(), None);
}

#[test]
fn put_replaces_and_delete_removes() {
    let store = FakeObjectStore::default();
    store.put_now("k", vec![1], "a/b").unwrap();
    store.put_now("k", vec![2], "a/b").unwrap();

    assert_eq!(store.get_now("k").unwrap().unwrap().bytes, vec![2]);
    assert!(store.delete_now("k").unwrap());
    assert!(!store.delete_now("k").unwrap());
}

#[test]
fn keys_are_listed_in_order() {
    let store = FakeObjectStore::new();
    store.put_now("b", vec![], "a/b").unwrap();
    store.put_now("a", vec![], "a/b").unwrap();

    assert_eq!(store.keys().unwrap(), ["a", "b"]);
}

#[test]
fn a_failing_store_answers_unavailable_to_every_operation() {
    let store = FakeObjectStore::failing();

    assert_eq!(store.put_now("k", vec![], "a/b"), Err(Unavailable));
    assert_eq!(store.get_now("k"), Err(Unavailable));
    assert_eq!(store.delete_now("k"), Err(Unavailable));
    assert_eq!(store.keys(), Err(Unavailable));
    assert_eq!(Unavailable.to_string(), "the object store is unavailable");
}

#[test]
fn a_poisoned_store_still_works() {
    let store = Arc::new(FakeObjectStore::new());
    let poisoner = Arc::clone(&store);
    let joined = std::thread::spawn(move || {
        let _guard = poisoner.objects.lock().unwrap();
        panic!("poison");
    })
    .join();
    assert!(joined.is_err());

    store.put_now("k", vec![1], "a/b").unwrap();

    assert!(store.get_now("k").unwrap().is_some());
}

#[test]
fn the_port_stores_reads_and_removes() {
    let store = FakeObjectStore::new();
    let port: &dyn ObjectStore = &store;

    block_on(async {
        port.put("k", vec![1], "a/b").await.unwrap();
        assert_eq!(port.get("k").await.unwrap().unwrap().bytes, vec![1]);
        port.delete("k").await.unwrap();
        assert_eq!(port.get("k").await.unwrap(), None);
    });
}

#[test]
fn a_failing_store_answers_the_port_with_a_storage_error() {
    let store = FakeObjectStore::failing();
    let port: &dyn ObjectStore = &store;

    block_on(async {
        assert!(port.put("k", vec![], "a/b").await.is_err());
        assert!(port.get("k").await.is_err());
        assert!(port.delete("k").await.is_err());
    });
}
