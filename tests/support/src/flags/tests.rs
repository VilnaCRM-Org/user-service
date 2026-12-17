use std::sync::Arc;

use shared_domain::port::flags::FlagEvaluator;

use super::FakeFlags;
use crate::block_on;

#[test]
fn a_set_flag_has_its_value_and_an_unset_flag_its_default() {
    let flags = FakeFlags::new();
    flags.set("on", true);
    flags.set("off", false);

    assert!(flags.value_of("on", false));
    assert!(!flags.value_of("off", true));
    assert!(flags.value_of("unset", true));
    assert!(!flags.value_of("unset", false));
}

#[test]
fn a_failing_relay_gives_every_flag_its_default() {
    let flags = FakeFlags::failing();
    flags.set("on", true);

    assert!(!flags.value_of("on", false));
    assert!(flags.value_of("on", true));
}

#[test]
fn the_default_double_is_a_working_relay() {
    assert!(!FakeFlags::default().value_of("any", false));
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

    assert!(flags.value_of("on", false));
}

#[test]
fn the_port_evaluates_like_the_inherent_lookup() {
    let flags = FakeFlags::new();
    flags.set("on", true);
    let port: &dyn FlagEvaluator = &flags;

    assert!(block_on(port.evaluate("on", false)));
    assert!(!block_on(port.evaluate("unset", false)));
}
