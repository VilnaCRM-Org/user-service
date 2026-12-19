use std::error::Error as _;

use super::StorageError;

#[test]
fn a_storage_error_keeps_its_cause() {
    let error = StorageError::new("bucket missing");

    assert_eq!(error.to_string(), "the object store failed");
    assert_eq!(error.source().unwrap().to_string(), "bucket missing");
}
