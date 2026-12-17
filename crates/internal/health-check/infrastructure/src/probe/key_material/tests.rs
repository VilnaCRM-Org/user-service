use std::path::PathBuf;

use health_check_domain::{Dependency, HealthProbe as _};
use test_support::keys::{jwt_private_key_file, jwt_public_key_file};

use super::KeyMaterialProbe;

fn manifest(file: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(file)
}

#[tokio::test]
async fn readable_key_files_pass() {
    let probe = KeyMaterialProbe::new(vec![jwt_private_key_file(), jwt_public_key_file()]);

    probe.check().await.unwrap();
}

#[tokio::test]
async fn no_files_pass() {
    KeyMaterialProbe::new(Vec::new()).check().await.unwrap();
}

#[tokio::test]
async fn a_missing_file_fails_and_names_it() {
    let missing = manifest("missing.pem");
    let probe = KeyMaterialProbe::new(vec![jwt_private_key_file(), missing.clone()]);

    let error = probe.check().await.unwrap_err().to_string();

    assert!(error.contains(&missing.display().to_string()), "{error}");
}

#[tokio::test]
async fn a_path_that_is_no_file_fails() {
    let probe = KeyMaterialProbe::new(vec![manifest("src")]);

    assert!(probe.check().await.is_err());
}

#[tokio::test]
async fn an_empty_file_fails() {
    let empty = std::env::temp_dir().join("health-check-empty-key.pem");
    std::fs::write(&empty, b"").unwrap();
    let probe = KeyMaterialProbe::new(vec![empty.clone()]);

    let error = probe.check().await.unwrap_err().to_string();

    std::fs::remove_file(&empty).unwrap();
    assert!(error.ends_with("is empty"), "{error}");
}

#[test]
fn the_probe_stands_for_the_key_material() {
    assert_eq!(
        KeyMaterialProbe::new(Vec::new()).dependency(),
        Dependency::KeyMaterial
    );
}
