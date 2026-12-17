use object_store::aws::AmazonS3Builder;
use object_store::path::Path;
use object_store::{Attribute, ObjectStoreExt as _};
use shared_domain::port::storage::{ObjectStore as _, StoredObject};
use shared_infrastructure::storage::{ObjectStorage, S3Settings, StorageSettings};

use super::support::bucket_settings;

fn bucket(settings: &S3Settings) -> ObjectStorage {
    ObjectStorage::new(&StorageSettings::S3(settings.clone())).unwrap()
}

/// A client of the same bucket that reads the headers the object was stored with.
fn raw_client(settings: &S3Settings) -> impl object_store::ObjectStore {
    AmazonS3Builder::new()
        .with_bucket_name(&settings.bucket)
        .with_region(&settings.region)
        .with_endpoint(settings.endpoint.clone().unwrap())
        .with_allow_http(true)
        .with_access_key_id(&settings.access_key_id)
        .with_secret_access_key(&settings.secret_access_key)
        .with_virtual_hosted_style_request(false)
        .build()
        .unwrap()
}

#[tokio::test]
async fn an_object_lands_in_the_bucket_with_the_headers_of_an_avatar_under_the_prefix() {
    let settings = bucket_settings("it-storage/");
    let storage = bucket(&settings);

    storage
        .put("headers.webp", vec![1, 2, 3], "image/webp")
        .await
        .unwrap();

    let stored = raw_client(&settings)
        .get(&Path::from("it-storage/headers.webp"))
        .await
        .unwrap();
    let attribute = |name: &Attribute| {
        stored
            .attributes
            .get(name)
            .map(|value| value.as_ref().to_owned())
    };
    assert_eq!(
        attribute(&Attribute::ContentType).as_deref(),
        Some("image/webp")
    );
    assert_eq!(
        attribute(&Attribute::CacheControl).as_deref(),
        Some("public, max-age=86400, immutable")
    );
    assert_eq!(
        attribute(&Attribute::ContentDisposition).as_deref(),
        Some("inline; filename=\"avatar.webp\"")
    );
    assert_eq!(stored.bytes().await.unwrap().to_vec(), vec![1, 2, 3]);
}

#[tokio::test]
async fn an_object_is_read_back_and_removed_from_the_bucket() {
    let storage = bucket(&bucket_settings("it-storage/"));

    storage
        .put("roundtrip.webp", vec![9, 8], "image/webp")
        .await
        .unwrap();

    assert_eq!(
        storage.get("roundtrip.webp").await.unwrap(),
        Some(StoredObject {
            bytes: vec![9, 8],
            content_type: "image/webp".to_owned()
        })
    );
    storage.delete("roundtrip.webp").await.unwrap();
    assert_eq!(storage.get("roundtrip.webp").await.unwrap(), None);
    storage.delete("roundtrip.webp").await.unwrap();
}

#[tokio::test]
async fn a_bucket_without_a_prefix_stores_under_the_bare_key() {
    let settings = bucket_settings("");
    let storage = bucket(&settings);

    storage
        .put("it-storage-bare.webp", vec![1], "image/webp")
        .await
        .unwrap();

    assert!(
        raw_client(&settings)
            .head(&Path::from("it-storage-bare.webp"))
            .await
            .is_ok()
    );
    storage.delete("it-storage-bare.webp").await.unwrap();
}

#[tokio::test]
async fn a_missing_bucket_is_a_storage_error() {
    let mut settings = bucket_settings("it-storage/");
    settings.bucket = "no-such-bucket".to_owned();
    let storage = bucket(&settings);

    assert!(storage.put("a.webp", vec![1], "image/webp").await.is_err());
}
