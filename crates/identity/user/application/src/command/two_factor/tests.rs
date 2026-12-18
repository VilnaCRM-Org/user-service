use shared_domain::{AggregateRoot as _, UuidGenerator as _};
use test_support::users::InMemoryUsers;
use user_domain::access_token::Principal;
use user_domain::user::{EventContext, User};

use super::doubles::{TOPIC, USER_ID, caller, now, user_record};
use super::{TwoFactorError, messages_of, outbox_of, resolve};

fn users() -> InMemoryUsers {
    InMemoryUsers::new().with(user_record(false, None))
}

#[tokio::test]
async fn the_account_of_the_token_is_resolved() {
    let user = resolve(&users(), &caller()).await.unwrap();

    assert_eq!(user.id().to_string(), USER_ID);
}

#[tokio::test]
async fn a_token_without_the_user_role_is_denied() {
    let service = Principal::new(USER_ID.to_owned(), None, vec!["ROLE_SERVICE".to_owned()]);

    let result = resolve(&users(), &service).await;

    assert!(matches!(result, Err(TwoFactorError::AccessDenied)));
}

#[tokio::test]
async fn an_account_that_is_gone_requires_authentication() {
    let gone = Principal::new(
        "018dd6ba-e901-7a8c-b27d-65d122caca00".to_owned(),
        None,
        vec!["ROLE_USER".to_owned()],
    );

    let result = resolve(&users(), &gone).await;

    assert!(matches!(
        result,
        Err(TwoFactorError::AuthenticationRequired)
    ));
}

#[tokio::test]
async fn a_failing_store_fails_the_lookup() {
    let result = resolve(&InMemoryUsers::failing(), &caller()).await;

    assert!(matches!(result, Err(TwoFactorError::Failed(_))));
}

fn user_with_event() -> User {
    let mut user = User::restore(user_record(false, Some("enc:S")));
    user.enable_two_factor(EventContext {
        event_id: test_support::id::SequenceUuidGenerator::starting_at(7).generate(),
        occurred_at: now(),
    });
    user
}

#[test]
fn the_envelope_carries_the_user_id_and_never_the_address() {
    let mut user = user_with_event();

    let messages = outbox_of(&mut user, TOPIC).unwrap();

    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].event_type, "user.two_factor_enabled");
    assert_eq!(messages[0].topic, TOPIC);
    assert_eq!(messages[0].key, USER_ID);
    assert!(messages[0].payload.contains(USER_ID));
    assert!(!messages[0].payload.contains("example.com"));
    assert!(user.pull_domain_events().is_empty());
}

#[test]
fn an_event_from_before_the_epoch_cannot_be_written() {
    let mut user = User::restore(user_record(false, Some("enc:S")));
    user.enable_two_factor(EventContext {
        event_id: test_support::id::SequenceUuidGenerator::starting_at(7).generate(),
        occurred_at: std::time::SystemTime::UNIX_EPOCH - std::time::Duration::from_secs(1),
    });

    assert!(messages_of(&user.pull_domain_events(), TOPIC).is_err());
}

#[tokio::test]
async fn the_doubles_answer_the_operations_that_the_checks_never_use() {
    use user_domain::two_factor::TwoFactorStore as _;

    use super::doubles::{FoundSession, GatedUsers, MemoryStore};

    let gated = GatedUsers {
        inner: InMemoryUsers::new(),
        save_fails: false,
    };
    test_support::exercise::user_repository(&gated).await;
    let found = FoundSession {
        session: None,
        failing: false,
    };
    test_support::exercise::session_store(&found).await;
    let store = MemoryStore::default();
    assert_eq!(store.delete_recovery_codes(USER_ID).await.unwrap(), 0);
}
