use std::path::PathBuf;
use std::time::Duration;

use shared_domain::port::storage::{ObjectStore as _, StoredObject};

use super::{ObjectStorage, S3Settings, StorageSettings, content_type_of};

/// A directory of its own for one test, removed with the guard.
struct Directory(PathBuf);

impl Directory {
    fn new(name: &str) -> Self {
        let directory = std::env::temp_dir().join(format!("storage-{name}-{}", std::process::id()));
        let _removed = std::fs::remove_dir_all(&directory);
        Self(directory)
    }

    fn storage(&self) -> ObjectStorage {
        ObjectStorage::new(&StorageSettings::Local {
            directory: self.0.clone(),
        })
        .unwrap()
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

fn unreachable_bucket(endpoint: Option<&str>) -> S3Settings {
    S3Settings {
        endpoint: endpoint.map(str::to_owned),
        region: "auto".to_owned(),
        bucket: "avatars".to_owned(),
        access_key_id: "key".to_owned(),
        secret_access_key: "hunter2".to_owned(),
        path_style: true,
        prefix: "avatars/".to_owned(),
        timeout: Duration::from_millis(300),
    }
}

#[tokio::test]
async fn the_local_driver_stores_reads_and_removes_under_its_directory() {
    let directory = Directory::new("roundtrip");
    let storage = directory.storage();

    storage
        .put("a/b.webp", vec![1, 2, 3], "image/webp")
        .await
        .unwrap();

    assert!(directory.0.join("a").join("b.webp").is_file());
    assert_eq!(
        storage.get("a/b.webp").await.unwrap(),
        Some(StoredObject {
            bytes: vec![1, 2, 3],
            content_type: "image/webp".to_owned()
        })
    );
    storage.delete("a/b.webp").await.unwrap();
    assert_eq!(storage.get("a/b.webp").await.unwrap(), None);
    storage.delete("a/b.webp").await.unwrap();
}

#[tokio::test]
async fn the_local_driver_creates_its_directory() {
    let directory = Directory::new("created");

    assert!(!directory.0.exists());
    directory.storage();

    assert!(directory.0.is_dir());
}

#[tokio::test]
async fn a_directory_that_cannot_be_created_is_a_storage_error() {
    let directory = Directory::new("blocked");
    std::fs::write(&directory.0, b"a file").unwrap();

    let refused = ObjectStorage::new(&StorageSettings::Local {
        directory: directory.0.join("below"),
    });

    assert!(refused.is_err());
    std::fs::remove_file(&directory.0).unwrap();
}

#[rstest::rstest]
#[case("avatars/a.webp", "image/webp")]
#[case("avatars/a.png", "application/octet-stream")]
fn the_content_type_of_a_bare_object_comes_from_its_key(#[case] key: &str, #[case] expected: &str) {
    assert_eq!(content_type_of(key), expected);
}

#[tokio::test]
async fn an_unreachable_bucket_is_a_storage_error_for_every_operation() {
    let storage = ObjectStorage::new(&StorageSettings::S3(unreachable_bucket(Some(
        "http://127.0.0.1:1",
    ))))
    .unwrap();

    assert!(storage.put("a.webp", vec![1], "image/webp").await.is_err());
    assert!(storage.get("a.webp").await.is_err());
    assert!(storage.delete("a.webp").await.is_err());
}

#[test]
fn a_bucket_without_an_endpoint_builds_for_the_regional_endpoint() {
    assert!(ObjectStorage::new(&StorageSettings::S3(unreachable_bucket(None))).is_ok());
    assert!(ObjectStorage::new(&StorageSettings::S3(unreachable_bucket(Some("")))).is_ok());
}

#[test]
fn a_bucket_over_tls_builds_without_allowing_plain_http() {
    let settings = unreachable_bucket(Some("https://account.r2.cloudflarestorage.com"));

    assert!(ObjectStorage::new(&StorageSettings::S3(settings)).is_ok());
}

#[test]
fn the_debug_text_hides_the_secret() {
    let text = format!("{:?}", unreachable_bucket(None));

    assert!(!text.contains("hunter2"));
    assert!(text.contains("avatars"));
}
