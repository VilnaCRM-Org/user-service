use shared_domain::port::flags::FlagEvaluator as _;

use super::{DefaultFlags, Flag, InMemoryFeatureFlags};

const EXAMPLE: Flag = Flag::off("example");

#[test]
fn a_declared_flag_is_off_by_default() {
    assert_eq!(
        EXAMPLE,
        Flag {
            key: "example",
            default: false
        }
    );
}

#[tokio::test]
async fn without_a_server_every_flag_takes_its_default() {
    assert!(!EXAMPLE.is_on(&DefaultFlags).await);
    let on = Flag {
        key: "on",
        default: true,
    };
    assert!(on.is_on(&DefaultFlags).await);
}

#[tokio::test]
async fn a_flag_set_in_memory_is_returned_and_others_keep_their_default() {
    let flags = InMemoryFeatureFlags::new();
    assert!(!EXAMPLE.is_on(&flags).await);

    flags.set("example", true);

    assert!(EXAMPLE.is_on(&flags).await);
    assert!(!Flag::off("other").is_on(&flags).await);
}

#[tokio::test]
async fn an_evaluator_without_subjects_answers_a_subject_like_the_service() {
    let flags = InMemoryFeatureFlags::new();
    flags.set("example", true);

    assert!(flags.evaluate_for("example", "customer-7", false).await);
    assert!(!flags.evaluate_for("unknown", "customer-7", false).await);
    assert!(DefaultFlags.evaluate_for("any", "customer-7", true).await);
    assert!(!DefaultFlags.evaluate_for("any", "customer-7", false).await);
}
