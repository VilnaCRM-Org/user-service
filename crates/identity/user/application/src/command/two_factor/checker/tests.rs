use std::sync::Arc;

use test_support::clock::FakeClock;
use user_domain::user::User;

use super::{CheckerPorts, CodeChecker, Consumed};
use crate::command::two_factor::TwoFactorError;
use crate::command::two_factor::doubles::{
    CODE, ENCRYPTED, FixedTotp, GuardFails, MemoryGuard, MemoryQueue, MemoryStore, NEXT_CODE,
    PrefixCipher, PrefixHasher, STEP, lockout_of, now, open_lockout, user_record,
};

struct Setup {
    checker: CodeChecker,
    store: Arc<MemoryStore>,
}

fn setup(store: MemoryStore, hasher: PrefixHasher) -> Setup {
    let store = Arc::new(store);
    let checker = CodeChecker::new(CheckerPorts {
        totp: Arc::new(FixedTotp),
        cipher: Arc::new(PrefixCipher::default()),
        store: Arc::<MemoryStore>::clone(&store),
        hasher: Arc::new(hasher),
        clock: Arc::new(FakeClock::at(now())),
        lockout: open_lockout(),
    });
    Setup { checker, store }
}

fn plain() -> Setup {
    setup(MemoryStore::default(), PrefixHasher::default())
}

fn user(secret: Option<&str>) -> User {
    User::restore(user_record(true, secret))
}

fn failing_error(error: &TwoFactorError) -> bool {
    matches!(error, TwoFactorError::Failed(_))
}

#[test]
fn a_code_of_the_window_gives_its_time_step_for_the_setup_without_spending_it() {
    let setup = plain();

    assert_eq!(
        setup
            .checker
            .verify_for_setup(&user(Some(ENCRYPTED)), CODE)
            .unwrap(),
        STEP
    );
    assert_eq!(*setup.store.last_step.lock().unwrap(), None);
}

#[tokio::test]
async fn once_the_confirmation_stored_its_step_the_same_code_is_refused_and_the_next_one_accepted()
{
    let setup = setup(
        MemoryStore {
            last_step: std::sync::Mutex::new(Some(STEP)),
            ..MemoryStore::default()
        },
        PrefixHasher::default(),
    );
    let user = user(Some(ENCRYPTED));

    let same = setup.checker.verify_and_consume(&user, CODE).await;
    let next = setup.checker.verify_and_consume(&user, NEXT_CODE).await;

    assert!(matches!(same, Err(TwoFactorError::CodeInvalid)));
    assert_eq!(next.unwrap(), Consumed::Totp);
    assert_eq!(*setup.store.last_step.lock().unwrap(), Some(STEP + 1));
}

#[test]
fn a_wrong_code_a_wrong_shape_and_a_missing_secret_are_invalid_for_the_setup() {
    let checker = plain().checker;
    let with_secret = user(Some(ENCRYPTED));

    for (user, code) in [
        (&with_secret, "000000"),
        (&with_secret, "12345"),
        (&with_secret, "abcdef"),
        (&user(None), CODE),
        (&user(Some("not-encrypted")), CODE),
    ] {
        assert!(matches!(
            checker.verify_for_setup(user, code),
            Err(TwoFactorError::CodeInvalid)
        ));
    }
}

#[tokio::test]
async fn a_totp_code_is_spent_once() {
    let setup = plain();
    let user = user(Some(ENCRYPTED));

    let first = setup.checker.verify_and_consume(&user, CODE).await;
    let second = setup.checker.verify_and_consume(&user, CODE).await;

    assert_eq!(first.unwrap(), Consumed::Totp);
    assert!(matches!(second, Err(TwoFactorError::CodeInvalid)));
    assert_eq!(*setup.store.last_step.lock().unwrap(), Some(STEP));
}

#[tokio::test]
async fn a_wrong_totp_code_spends_nothing() {
    let setup = plain();

    let result = setup
        .checker
        .verify_and_consume(&user(Some(ENCRYPTED)), "000000")
        .await;

    assert!(matches!(result, Err(TwoFactorError::CodeInvalid)));
    assert_eq!(*setup.store.last_step.lock().unwrap(), None);
}

#[tokio::test]
async fn a_failing_store_fails_the_totp_check() {
    let setup = setup(
        MemoryStore {
            failing: true,
            ..MemoryStore::default()
        },
        PrefixHasher::default(),
    );

    let result = setup
        .checker
        .verify_and_consume(&user(Some(ENCRYPTED)), CODE)
        .await;

    assert!(failing_error(&result.unwrap_err()));
}

#[tokio::test]
async fn a_recovery_code_is_spent_once() {
    let setup = plain();
    setup.store.put("r1", "AAAA-0001", false);
    setup.store.put("r2", "AAAA-0002", false);
    let user = user(Some(ENCRYPTED));

    let first = setup.checker.verify_and_consume(&user, "AAAA-0002").await;
    let second = setup.checker.verify_and_consume(&user, "AAAA-0002").await;

    assert_eq!(first.unwrap(), Consumed::RecoveryCode);
    assert!(matches!(second, Err(TwoFactorError::CodeInvalid)));
    let stored = setup.store.stored();
    assert!(!stored[0].is_used());
    assert!(stored[1].is_used());
}

#[tokio::test]
async fn a_used_or_unknown_recovery_code_is_invalid() {
    let setup = plain();
    setup.store.put("r1", "AAAA-0001", true);

    for code in ["AAAA-0001", "BBBB-0002"] {
        let result = setup
            .checker
            .verify_and_consume(&user(Some(ENCRYPTED)), code)
            .await;
        assert!(matches!(result, Err(TwoFactorError::CodeInvalid)));
    }
}

#[tokio::test]
async fn a_recovery_code_that_another_attempt_spent_first_is_invalid() {
    let setup = setup(
        MemoryStore {
            lose_race: true,
            ..MemoryStore::default()
        },
        PrefixHasher::default(),
    );
    setup.store.put("r1", "AAAA-0001", false);

    let result = setup
        .checker
        .verify_and_consume(&user(Some(ENCRYPTED)), "AAAA-0001")
        .await;

    assert!(matches!(result, Err(TwoFactorError::CodeInvalid)));
}

#[tokio::test]
async fn a_failing_hasher_or_store_fails_the_recovery_check() {
    let hasher = setup(
        MemoryStore::default(),
        PrefixHasher {
            failing: true,
            ..PrefixHasher::default()
        },
    );
    hasher.store.put("r1", "AAAA-0001", false);
    let store = setup(
        MemoryStore {
            failing: true,
            ..MemoryStore::default()
        },
        PrefixHasher::default(),
    );

    for setup in [hasher, store] {
        let result = setup
            .checker
            .verify_and_consume(&user(Some(ENCRYPTED)), "AAAA-0001")
            .await;
        assert!(failing_error(&result.unwrap_err()));
    }
}

#[tokio::test]
async fn a_code_of_neither_shape_is_invalid() {
    let checker = plain().checker;

    for code in ["", "12345", "1234567", "abcd-efgh", "AAAA0001"] {
        let result = checker
            .verify_and_consume(&user(Some(ENCRYPTED)), code)
            .await;
        assert!(matches!(result, Err(TwoFactorError::CodeInvalid)), "{code}");
    }
}

/// A checker whose account locks after `limit` wrong codes, with the guard and the queue.
fn guarded(
    limit: u32,
) -> (
    CodeChecker,
    Arc<MemoryGuard>,
    Arc<MemoryQueue>,
    Arc<MemoryStore>,
) {
    guarded_by(MemoryGuard::new(limit))
}

fn guarded_by(
    guard: MemoryGuard,
) -> (
    CodeChecker,
    Arc<MemoryGuard>,
    Arc<MemoryQueue>,
    Arc<MemoryStore>,
) {
    let guard = Arc::new(guard);
    let queue = Arc::new(MemoryQueue::default());
    let store = Arc::new(MemoryStore::default());
    let checker = CodeChecker::new(CheckerPorts {
        totp: Arc::new(FixedTotp),
        cipher: Arc::new(PrefixCipher::default()),
        store: Arc::<MemoryStore>::clone(&store),
        hasher: Arc::new(PrefixHasher::default()),
        clock: Arc::new(FakeClock::at(now())),
        lockout: lockout_of(&guard, &queue, true),
    });
    (checker, guard, queue, store)
}

#[tokio::test]
async fn wrong_codes_of_the_account_lock_its_second_factor_and_a_correct_code_is_refused() {
    let (checker, guard, queue, store) = guarded(3);
    let user = user(Some(ENCRYPTED));

    let first = checker.verify_and_consume(&user, "000000").await;
    let second = checker.verify_and_consume(&user, "111111").await;
    let locking = checker.verify_and_consume(&user, "222222").await;
    let correct = checker.verify_and_consume(&user, CODE).await;

    assert!(matches!(first, Err(TwoFactorError::CodeInvalid)));
    assert!(matches!(second, Err(TwoFactorError::CodeInvalid)));
    assert!(matches!(
        locking,
        Err(TwoFactorError::TooManyAttempts { retry_after }) if retry_after == std::time::Duration::from_mins(15)
    ));
    assert!(matches!(
        correct,
        Err(TwoFactorError::TooManyAttempts { .. })
    ));
    assert_eq!(
        *store.last_step.lock().unwrap(),
        None,
        "a locked account spends nothing"
    );
    assert!(guard.is_set());
    assert_eq!(queue.messages.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_correct_code_forgets_the_wrong_ones_before_it() {
    let (checker, guard, _queue, _store) = guarded(3);
    let user = user(Some(ENCRYPTED));
    checker
        .verify_and_consume(&user, "000000")
        .await
        .unwrap_err();
    checker
        .verify_and_consume(&user, "111111")
        .await
        .unwrap_err();

    assert_eq!(
        checker.verify_and_consume(&user, CODE).await.unwrap(),
        Consumed::Totp
    );
    assert_eq!(guard.failures(), 0);
    checker
        .verify_and_consume(&user, "000000")
        .await
        .unwrap_err();
    checker
        .verify_and_consume(&user, "111111")
        .await
        .unwrap_err();
    assert!(!guard.is_set());
}

#[tokio::test]
async fn a_wrong_recovery_code_and_a_wrong_shape_count_as_wrong_codes() {
    let (checker, guard, _queue, _store) = guarded(10);
    let user = user(Some(ENCRYPTED));

    checker.verify(&user, "abcd-efgh-ijkl").await.unwrap_err();
    checker.verify(&user, "not a code").await.unwrap_err();

    assert_eq!(guard.failures(), 2);
}

#[tokio::test]
async fn a_failing_store_is_not_counted_as_a_wrong_code() {
    let guard = Arc::new(MemoryGuard::new(10));
    let queue = Arc::new(MemoryQueue::default());
    let checker = CodeChecker::new(CheckerPorts {
        totp: Arc::new(FixedTotp),
        cipher: Arc::new(PrefixCipher::default()),
        store: Arc::new(MemoryStore {
            failing: true,
            ..MemoryStore::default()
        }),
        hasher: Arc::new(PrefixHasher::default()),
        clock: Arc::new(FakeClock::at(now())),
        lockout: lockout_of(&guard, &queue, true),
    });

    let result = checker.verify(&user(Some(ENCRYPTED)), CODE).await;

    assert!(failing_error(&result.unwrap_err()));
    assert_eq!(guard.failures(), 0);
}

#[tokio::test]
async fn a_lockout_store_that_cannot_answer_refuses_the_check_before_the_code_is_looked_at() {
    for fails in [GuardFails::Reading, GuardFails::Counting] {
        let (checker, _guard, _queue, store) = guarded_by(MemoryGuard {
            fails,
            ..MemoryGuard::new(3)
        });
        let code = if fails == GuardFails::Reading {
            CODE
        } else {
            "000000"
        };

        let result = checker.verify(&user(Some(ENCRYPTED)), code).await;

        assert!(failing_error(&result.unwrap_err()));
        assert_eq!(*store.last_step.lock().unwrap(), None);
    }
}

#[tokio::test]
async fn a_correct_code_is_accepted_when_the_count_cannot_be_forgotten() {
    let (checker, _guard, _queue, _store) = guarded_by(MemoryGuard {
        fails: GuardFails::Clearing,
        ..MemoryGuard::new(3)
    });

    let result = checker
        .verify_and_consume(&user(Some(ENCRYPTED)), CODE)
        .await;

    assert_eq!(result.unwrap(), Consumed::Totp);
}

#[tokio::test]
async fn the_setup_check_does_not_count_or_lock() {
    let (checker, guard, _queue, _store) = guarded(1);

    assert!(
        checker
            .verify_for_setup(&user(Some(ENCRYPTED)), "000000")
            .is_err()
    );

    assert_eq!(guard.failures(), 0);
}
