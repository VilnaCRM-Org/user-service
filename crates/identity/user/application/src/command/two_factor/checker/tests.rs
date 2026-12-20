use std::sync::Arc;

use test_support::clock::FakeClock;
use user_domain::user::User;

use super::{CheckerPorts, CodeChecker, Consumed};
use crate::command::two_factor::TwoFactorError;
use crate::command::two_factor::doubles::{
    CODE, ENCRYPTED, FixedTotp, MemoryStore, NEXT_CODE, PrefixCipher, PrefixHasher, STEP, now,
    user_record,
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
    let hasher = setup(MemoryStore::default(), PrefixHasher { failing: true });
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
