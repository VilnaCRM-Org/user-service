use axum::http::StatusCode;
use test_support::log::LogRecorder;
use tracing::Level;

use super::StorageError;
use crate::http::problem::Problem;

#[test]
fn a_storage_failure_is_a_503_without_the_text_of_the_store() {
    let (recorder, _guard) = LogRecorder::install();

    let problem = Problem::from(StorageError::new("bucket secret-name is gone"));

    assert_eq!(problem.status, StatusCode::SERVICE_UNAVAILABLE.as_u16());
    assert_eq!(problem.title, "Service Unavailable");
    assert_eq!(problem.detail, None);
    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, Level::ERROR);
    assert!(
        lines[0]
            .field("error")
            .is_some_and(|text| text.contains("bucket secret-name is gone"))
    );
}
