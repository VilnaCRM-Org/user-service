use std::sync::Arc;
use std::time::{Duration, SystemTime};

use shared_domain::Clock;

use super::FakeClock;

#[test]
fn shows_the_time_it_was_created_with() {
    let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let clock: &dyn Clock = &FakeClock::at(time);

    assert_eq!(clock.now(), time);
    assert_eq!(clock.now(), time);
}

#[test]
fn every_holder_sees_an_advance_in_minutes() {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    let reader: Arc<dyn Clock> = Arc::<FakeClock>::clone(&clock);

    clock.advance_minutes(5);

    assert_eq!(
        reader.now(),
        SystemTime::UNIX_EPOCH + Duration::from_secs(300)
    );
}

#[test]
fn advances_add_up() {
    let clock = FakeClock::at(SystemTime::UNIX_EPOCH);

    clock.advance(Duration::from_secs(1));
    clock.advance(Duration::from_secs(2));

    assert_eq!(clock.now(), SystemTime::UNIX_EPOCH + Duration::from_secs(3));
}

#[test]
fn an_advance_past_the_end_of_time_changes_nothing() {
    let clock = FakeClock::at(SystemTime::UNIX_EPOCH);
    let far = Duration::from_secs(u64::MAX);

    clock.advance(far);

    assert_eq!(clock.now(), SystemTime::UNIX_EPOCH);
}

#[test]
fn a_huge_number_of_minutes_saturates() {
    let clock = FakeClock::at(SystemTime::UNIX_EPOCH);

    clock.advance_minutes(u64::MAX);

    assert!(clock.now() >= SystemTime::UNIX_EPOCH);
}

#[test]
fn a_poisoned_clock_still_reads() {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    let poisoner = Arc::clone(&clock);
    let joined = std::thread::spawn(move || {
        let _guard = poisoner.0.lock().unwrap();
        panic!("poison");
    })
    .join();
    assert!(joined.is_err());

    clock.advance(Duration::from_secs(1));

    assert_eq!(clock.now(), SystemTime::UNIX_EPOCH + Duration::from_secs(1));
}
