use std::sync::Arc;

use test_support::object_store::FakeObjectStore;

use super::{AvatarPorts, settings};
use crate::bootstrap::tests::config;
use shared_infrastructure::storage::StorageSettings;

#[test]
fn only_the_local_driver_serves_the_images_itself() {
    let mut config = config("test");
    config.avatars.storage_driver = "local".to_owned();
    assert!(AvatarPorts::unconnected(&config, Arc::new(FakeObjectStore::new())).serves_itself);
    config.avatars.storage_driver = "s3".to_owned();
    assert!(!AvatarPorts::unconnected(&config, Arc::new(FakeObjectStore::new())).serves_itself);
}

#[test]
fn the_s3_driver_reads_the_bucket_settings_of_the_configuration() {
    let mut config = config("test");
    config.avatars.storage_driver = "s3".to_owned();
    config.avatars.s3_bucket = "bucket".to_owned();
    config.avatars.s3_prefix = "avatars/".to_owned();
    let StorageSettings::S3(s3) = settings(&config) else {
        panic!("the s3 driver was expected");
    };
    assert_eq!(s3.bucket, "bucket");
    assert_eq!(s3.prefix, "avatars/");
    assert_eq!(s3.timeout, config.request_timeout);
}

#[tokio::test]
async fn the_local_driver_stores_under_the_configured_directory() {
    let directory = std::env::temp_dir().join(format!("avatars-{}", std::process::id()));
    let mut config = config("test");
    config.avatars.storage_driver = "local".to_owned();
    config.avatars.storage_path = directory.to_str().unwrap().to_owned();
    let ports = AvatarPorts::connect(&config).unwrap();
    ports
        .store
        .put(
            "0123456789abcdef0123456789abcdef.webp",
            b"image".to_vec(),
            "image/webp",
        )
        .await
        .unwrap();
    assert!(
        directory
            .join("0123456789abcdef0123456789abcdef.webp")
            .is_file()
    );
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn an_unusable_directory_is_a_storage_error() {
    let mut config = config("test");
    config.avatars.storage_driver = "local".to_owned();
    config.avatars.storage_path = "/proc/avatars/none".to_owned();
    assert!(AvatarPorts::connect(&config).is_err());
}

#[test]
fn the_s3_driver_connects_without_touching_the_network() {
    let mut config = config("test");
    config.avatars.storage_driver = "s3".to_owned();
    assert!(AvatarPorts::connect(&config).is_ok());
}
