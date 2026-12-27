use std::sync::Arc;
use std::time::Duration;

use shared_domain::Uuid;

use super::{NOTIFICATION_TYPE, SecondFactorLockout};
use crate::command::two_factor::TwoFactorError;
use crate::command::two_factor::doubles::{
    GuardFails, MemoryGuard, MemoryQueue, USER_ID, lockout_of,
};
use crate::subscriber::account_notifications::AccountNotificationSettings;
use std::time::UNIX_EPOCH;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::log::LogRecorder;

fn owner() -> Uuid {
    Uuid::parse(USER_ID).unwrap()
}

fn rig(limit: u32) -> (Arc<MemoryGuard>, Arc<MemoryQueue>) {
    (
        Arc::new(MemoryGuard::new(limit)),
        Arc::new(MemoryQueue::default()),
    )
}

#[tokio::test]
async fn an_open_account_passes_the_check() {
    let (guard, queue) = rig(2);

    assert!(
        lockout_of(&guard, &queue, true)
            .assert_open(owner())
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn a_locked_account_is_refused_with_the_lock_time() {
    let (guard, queue) = rig(1);
    let lockout = lockout_of(&guard, &queue, true);
    lockout.refused(owner()).await.unwrap();

    let error = lockout.assert_open(owner()).await.unwrap_err();

    assert!(matches!(
        error,
        TwoFactorError::TooManyAttempts { retry_after } if retry_after == Duration::from_mins(15)
    ));
}

#[tokio::test]
async fn a_wrong_code_below_the_limit_is_a_plain_refusal_and_tells_nobody() {
    let (guard, queue) = rig(2);

    let error = lockout_of(&guard, &queue, true)
        .refused(owner())
        .await
        .unwrap();

    assert!(matches!(error, TwoFactorError::CodeInvalid));
    assert_eq!(guard.failures(), 1);
    assert!(queue.messages.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_wrong_code_that_reaches_the_limit_locks_and_tells_the_owner_once() {
    let (guard, queue) = rig(2);
    let lockout = lockout_of(&guard, &queue, true);
    lockout.refused(owner()).await.unwrap();

    let error = lockout.refused(owner()).await.unwrap();
    let again = lockout.refused(owner()).await.unwrap();

    assert!(matches!(error, TwoFactorError::TooManyAttempts { .. }));
    assert!(matches!(again, TwoFactorError::TooManyAttempts { .. }));
    let messages = queue.messages.lock().unwrap().clone();
    let [message] = messages.as_slice() else {
        panic!("expected one notification, got {messages:?}");
    };
    assert_eq!(message.event_type, NOTIFICATION_TYPE);
    assert_eq!(message.topic, "notifications");
    assert_eq!(message.key, USER_ID);
    let record: serde_json::Value = serde_json::from_str(&message.payload).unwrap();
    assert_eq!(record["type"], "user.account.two_factor_locked");
    assert_eq!(record["userId"], USER_ID);
    assert_eq!(record["data"]["code"], "two_factor_locked");
    assert_eq!(record["data"]["params"]["lockSeconds"], 900);
}

#[tokio::test]
async fn no_notification_is_queued_while_account_notifications_are_off() {
    let (guard, queue) = rig(1);

    let error = lockout_of(&guard, &queue, false)
        .refused(owner())
        .await
        .unwrap();

    assert!(matches!(error, TwoFactorError::TooManyAttempts { .. }));
    assert!(queue.messages.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_queue_that_fails_does_not_unlock_the_account() {
    let (log, _guard) = LogRecorder::install();
    let guard = Arc::new(MemoryGuard::new(1));
    let queue = Arc::new(MemoryQueue {
        failing: true,
        ..MemoryQueue::default()
    });

    let error = lockout_of(&guard, &queue, true)
        .refused(owner())
        .await
        .unwrap();

    assert!(matches!(error, TwoFactorError::TooManyAttempts { .. }));
    assert!(guard.is_set());
    let lines = log.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(
        lines[0].message,
        "the notice of a locked second factor could not be queued"
    );
}

#[tokio::test]
async fn a_correct_code_forgets_the_count() {
    let (guard, queue) = rig(3);
    let lockout = lockout_of(&guard, &queue, true);
    lockout.refused(owner()).await.unwrap();

    lockout.forgiven(owner()).await;

    assert_eq!(guard.failures(), 0);
    assert_eq!(*guard.clears.lock().unwrap(), 1);
}

#[tokio::test]
async fn a_store_that_fails_to_forget_does_not_fail_a_correct_code() {
    let (log, _guard) = LogRecorder::install();
    let guard = Arc::new(MemoryGuard {
        fails: GuardFails::Clearing,
        ..MemoryGuard::new(3)
    });
    let queue = Arc::new(MemoryQueue::default());

    lockout_of(&guard, &queue, true).forgiven(owner()).await;

    assert_eq!(*guard.clears.lock().unwrap(), 0);
    let lines = log.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(
        lines[0].message,
        "the wrong second-factor codes of an account could not be cleared"
    );
}

#[tokio::test]
async fn a_store_that_cannot_answer_fails_the_check_closed() {
    for fails in [GuardFails::Reading, GuardFails::Counting] {
        let guard = Arc::new(MemoryGuard {
            fails,
            ..MemoryGuard::new(3)
        });
        let queue = Arc::new(MemoryQueue::default());
        let lockout = lockout_of(&guard, &queue, true);

        let error = if fails == GuardFails::Reading {
            lockout.assert_open(owner()).await.unwrap_err()
        } else {
            lockout.refused(owner()).await.unwrap_err()
        };

        assert!(matches!(error, TwoFactorError::Failed(_)));
    }
}

#[tokio::test]
async fn a_notice_that_cannot_be_built_is_dropped_and_the_account_stays_locked() {
    let (log, _guard) = LogRecorder::install();
    let (guard, queue) = rig(1);
    let before_the_epoch = UNIX_EPOCH.checked_sub(Duration::from_secs(1)).unwrap();
    let lockout = SecondFactorLockout::new(
        Arc::<MemoryGuard>::clone(&guard),
        Arc::<MemoryQueue>::clone(&queue),
        AccountNotificationSettings {
            enabled: true,
            topic: "notifications".to_owned(),
        },
        Arc::new(FakeClock::at(before_the_epoch)),
        Arc::new(SequenceUuidGenerator::starting_at(5_000)),
    );

    let error = lockout.refused(owner()).await.unwrap();

    assert!(matches!(error, TwoFactorError::TooManyAttempts { .. }));
    assert!(guard.is_set());
    assert!(queue.messages.lock().unwrap().is_empty());
    let lines = log.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(
        lines[0].message,
        "the notice of a locked second factor cannot be built"
    );
}
