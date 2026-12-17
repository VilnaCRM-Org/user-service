use std::sync::Arc;

use super::{FakeObjectStore, StoredObject, Unavailable};

#[test]
fn an_object_is_read_back_with_its_content_type() {
    let store = FakeObjectStore::new();

    store
        .put("avatars/a.webp", vec![1, 2, 3], "image/webp")
        .unwrap();

    assert_eq!(
        store.get("avatars/a.webp").unwrap(),
        Some(StoredObject {
            bytes: vec![1, 2, 3],
            content_type: "image/webp".to_owned()
        })
    );
    assert_eq!(store.get("missing").unwrap(), None);
}

#[test]
fn put_replaces_and_delete_removes() {
    let store = FakeObjectStore::default();
    store.put("k", vec![1], "a/b").unwrap();
    store.put("k", vec![2], "a/b").unwrap();

    assert_eq!(store.get("k").unwrap().unwrap().bytes, vec![2]);
    assert!(store.delete("k").unwrap());
    assert!(!store.delete("k").unwrap());
}

#[test]
fn keys_are_listed_in_order() {
    let store = FakeObjectStore::new();
    store.put("b", vec![], "a/b").unwrap();
    store.put("a", vec![], "a/b").unwrap();

    assert_eq!(store.keys().unwrap(), ["a", "b"]);
}

#[test]
fn a_failing_store_answers_unavailable_to_every_operation() {
    let store = FakeObjectStore::failing();

    assert_eq!(store.put("k", vec![], "a/b"), Err(Unavailable));
    assert_eq!(store.get("k"), Err(Unavailable));
    assert_eq!(store.delete("k"), Err(Unavailable));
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

    store.put("k", vec![1], "a/b").unwrap();

    assert!(store.get("k").unwrap().is_some());
}
