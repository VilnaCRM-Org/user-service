use super::{MutationSlots, QuerySlots};

#[test]
fn the_roots_are_debug_without_exposing_their_content() {
    assert_eq!(format!("{:?}", QuerySlots::default()), "QuerySlots { .. }");
    assert_eq!(
        format!("{:?}", MutationSlots::default()),
        "MutationSlots { .. }"
    );
}
