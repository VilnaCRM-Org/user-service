use super::{BacklogUnavailable, ConsumerBacklogUnavailable};

#[test]
fn the_unreadable_backlogs_say_which_one_without_detail() {
    assert_eq!(
        BacklogUnavailable.to_string(),
        "the backlog of the outbox could not be read"
    );
    assert_eq!(
        ConsumerBacklogUnavailable.to_string(),
        "the offsets of the consumer or dead-letter topics could not be read"
    );
}
