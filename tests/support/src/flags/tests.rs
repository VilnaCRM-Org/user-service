use std::sync::Arc;

use super::FakeFlags;

#[test]
fn a_set_flag_has_its_value_and_an_unset_flag_its_default() {
    let flags = FakeFlags::new();
    flags.set("on", true);
    flags.set("off", false);

    assert!(flags.evaluate("on", false));
    assert!(!flags.evaluate("off", true));
    assert!(flags.evaluate("unset", true));
    assert!(!flags.evaluate("unset", false));
}

#[test]
fn a_failing_relay_gives_every_flag_its_default() {
    let flags = FakeFlags::failing();
    flags.set("on", true);

    assert!(!flags.evaluate("on", false));
    assert!(flags.evaluate("on", true));
}

#[test]
fn the_default_double_is_a_working_relay() {
    assert!(!FakeFlags::default().evaluate("any", false));
}

#[test]
fn a_poisoned_relay_still_works() {
    let flags = Arc::new(FakeFlags::new());
    let poisoner = Arc::clone(&flags);
    let joined = std::thread::spawn(move || {
        let _guard = poisoner.values.lock().unwrap();
        panic!("poison");
    })
    .join();
    assert!(joined.is_err());
    flags.set("on", true);

    assert!(flags.evaluate("on", false));
}
