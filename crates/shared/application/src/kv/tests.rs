use std::time::Duration;

use test_support::log::LogRecorder;
use tracing::Level;

use super::{FailMode, KeyValueError};

const UNAVAILABLE: KeyValueError = KeyValueError::Unavailable {
    retry_after: Duration::from_secs(1),
};

#[test]
fn a_success_passes_in_both_modes() {
    assert_eq!(FailMode::Closed.settle("f", Ok(Some(1)), None), Ok(Some(1)));
    assert_eq!(FailMode::Open.settle("f", Ok(Some(1)), None), Ok(Some(1)));
}

#[test]
fn a_closed_caller_gets_the_error_with_its_retry_hint() {
    let settled: Result<Option<u8>, _> = FailMode::Closed.settle("lockout", Err(UNAVAILABLE), None);

    assert_eq!(settled, Err(UNAVAILABLE));
}

#[test]
fn an_open_caller_gets_a_miss_and_a_warning() {
    let (recorder, _guard) = LogRecorder::install();

    let settled: Result<Option<u8>, _> = FailMode::Open.settle("user", Err(UNAVAILABLE), None);

    assert_eq!(settled, Ok(None));
    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, Level::WARN);
    assert_eq!(lines[0].field("key_family"), Some("user"));
}
