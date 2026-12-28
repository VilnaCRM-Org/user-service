use std::sync::atomic::{AtomicU32, Ordering};

use rstest::rstest;
use test_support::log::LogRecorder;

use super::*;
use crate::cli::ServeArgs;

fn args(servers: Option<&str>) -> ServeArgs {
    let mut args = ServeArgs::default();
    args.database.url = Some("postgres://app:unused@127.0.0.1:1/app".to_owned());
    args.app_env = Some("test".to_owned());
    args.kafka.bootstrap_servers = servers.map(str::to_owned);
    args
}

#[test]
fn a_worker_needs_brokers() {
    let errors = settings(args(None)).unwrap_err();

    assert_eq!(errors.problems()[0].variable, "KAFKA_BOOTSTRAP_SERVERS");
    assert!(settings(args(Some("k:9092"))).is_ok());
}

/// A delete that removes `full` whole batches and then what `last` says.
async fn rounds(full: u32, last: Result<u64, ()>) -> u32 {
    let calls = AtomicU32::new(0);
    let delete = |limit: u32| {
        let call = calls.fetch_add(1, Ordering::Relaxed);
        async move {
            if call < full {
                Ok(u64::from(limit))
            } else {
                last.map_err(|()| sqlx::Error::PoolClosed)
            }
        }
    };
    purge_round(&delete).await;
    calls.load(Ordering::Relaxed)
}

#[rstest]
#[case::nothing(0, Ok(0), 1)]
#[case::a_partial_batch_ends_it(2, Ok(3), 3)]
#[case::a_failure_ends_it(1, Err(()), 2)]
#[case::the_round_is_bounded(100, Ok(0), PURGE_ROUND)]
#[tokio::test]
async fn a_round_deletes_in_batches(
    #[case] full: u32,
    #[case] last: Result<u64, ()>,
    #[case] calls: u32,
) {
    assert_eq!(rounds(full, last).await, calls);
}

#[tokio::test(start_paused = true)]
async fn a_round_runs_at_once_and_then_once_per_interval() {
    let calls = Arc::new(AtomicU32::new(0));
    let counter = Arc::clone(&calls);
    let task = spawn_purge(move |_limit| {
        counter.fetch_add(1, Ordering::Relaxed);
        async { Ok(0) }
    });

    tokio::time::sleep(PURGE_INTERVAL.saturating_mul(2) + Duration::from_secs(1)).await;
    task.abort();

    assert_eq!(calls.load(Ordering::Relaxed), 3);
}

#[tokio::test]
async fn a_failed_removal_is_logged() {
    let (recorder, _guard) = LogRecorder::install();

    rounds(0, Err(())).await;

    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::WARN);
    assert_eq!(lines[0].message, "old rows could not be removed");
}
