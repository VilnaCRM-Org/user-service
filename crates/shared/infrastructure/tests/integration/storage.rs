use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use object_store::aws::AmazonS3Builder;
use object_store::path::Path;
use object_store::{Attribute, ObjectStoreExt as _};
use shared_domain::port::storage::{ObjectStore as _, StoredObject};
use shared_infrastructure::storage::{ObjectStorage, S3Settings, StorageSettings};

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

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

/// A relay that counts the connections it accepts and answers each with `answer`, or, with `None`,
/// with silence.
#[expect(
    clippy::disallowed_methods,
    reason = "a store that fails on purpose needs a listener of its own"
)]
async fn failing_store(answer: Option<&'static str>) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let accepted = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&accepted);
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _peer)) = listener.accept().await else {
                return;
            };
            counter.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let mut buffer = [0_u8; 4096];
                let _read = stream.read(&mut buffer).await;
                match answer {
                    Some(text) => {
                        let _written = stream.write_all(text.as_bytes()).await;
                        let _closed = stream.shutdown().await;
                    }
                    None => tokio::time::sleep(Duration::from_secs(30)).await,
                }
            });
        }
    });
    (url, accepted)
}

fn bucket_at(url: &str, timeout: Duration) -> ObjectStorage {
    bucket(&S3Settings {
        endpoint: Some(url.to_owned()),
        region: "auto".to_owned(),
        bucket: "avatars".to_owned(),
        access_key_id: "key".to_owned(),
        secret_access_key: "secret".to_owned(),
        path_style: true,
        prefix: "retry/".to_owned(),
        timeout,
    })
}

#[tokio::test]
async fn a_failing_bucket_is_asked_the_first_time_and_twice_more() {
    let (url, accepted) = failing_store(Some(
        "HTTP/1.1 503 Service Unavailable\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
    ))
    .await;

    let outcome = bucket_at(&url, Duration::from_secs(10)).get("a.webp").await;

    assert!(outcome.is_err());
    assert_eq!(accepted.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn a_bucket_that_does_not_answer_is_not_retried_after_the_time_limit() {
    let (url, accepted) = failing_store(None).await;

    let outcome = bucket_at(&url, Duration::from_millis(300))
        .get("a.webp")
        .await;

    assert!(outcome.is_err());
    assert_eq!(accepted.load(Ordering::SeqCst), 1);
}
