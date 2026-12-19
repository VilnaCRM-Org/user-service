use std::time::UNIX_EPOCH;

use test_support::clock::FakeClock;

use shared_domain::Clock;

use super::*;

fn moment() -> SystemTime {
    UNIX_EPOCH
        .checked_add(Duration::from_hours(498_514))
        .unwrap()
}

fn at(seconds: u64) -> SystemTime {
    moment().checked_add(Duration::from_secs(seconds)).unwrap()
}

fn path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("heartbeat-{}-{name}", std::process::id()))
}

#[test]
fn a_beat_creates_the_file_dated_by_the_clock() {
    let file = path("created");
    let beat = FileHeartbeat::new(file.clone(), Arc::new(FakeClock::at(moment())));

    beat.beat();

    assert_eq!(age(&file, moment()), Some(Duration::ZERO));
    assert_eq!(age(&file, at(30)), Some(Duration::from_secs(30)));
    drop(std::fs::remove_file(&file));
}

#[test]
fn a_later_beat_moves_the_date_of_the_file() {
    let file = path("moved");
    let clock = Arc::new(FakeClock::at(moment()));
    let shared: Arc<dyn Clock> = Arc::<FakeClock>::clone(&clock);
    let beat = FileHeartbeat::new(file.clone(), shared);
    beat.beat();

    clock.advance(Duration::from_secs(60));
    beat.beat();

    assert_eq!(age(&file, at(60)), Some(Duration::ZERO));
    drop(std::fs::remove_file(&file));
}

#[test]
fn a_beat_that_cannot_write_does_not_fail_the_loop() {
    let (recorder, _guard) = test_support::log::LogRecorder::install();
    let beat = FileHeartbeat::new(
        std::env::temp_dir()
            .join("no-such-directory-for-heartbeat")
            .join("file"),
        Arc::new(FakeClock::at(moment())),
    );

    beat.beat();

    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::WARN);
    assert_eq!(lines[0].message, "the heartbeat file could not be touched");
    assert!(
        lines[0]
            .field("error")
            .is_some_and(|error| !error.is_empty())
    );
}

#[test]
fn a_missing_file_has_no_age_and_is_not_alive() {
    let file = path("missing");

    assert_eq!(age(&file, moment()), None);
    assert!(!is_alive(&file, Duration::from_secs(60), moment()));
}

#[test]
fn a_file_is_alive_until_it_is_older_than_the_limit() {
    let file = path("alive");
    FileHeartbeat::new(file.clone(), Arc::new(FakeClock::at(moment()))).beat();
    let limit = Duration::from_secs(60);

    assert!(is_alive(&file, limit, at(60)));
    assert!(!is_alive(&file, limit, at(61)));
    assert!(is_alive(
        &file,
        limit,
        moment().checked_sub(Duration::from_secs(5)).unwrap()
    ));
    drop(std::fs::remove_file(&file));
}
