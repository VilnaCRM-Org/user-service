use std::sync::Arc;
use std::time::{Duration, SystemTime};

use shared_domain::{Command as _, CommandHandler as _, Uuid};
use test_support::clock::FakeClock;
use test_support::confirmations::InMemoryConfirmations;
use test_support::id::SequenceUuidGenerator;
use test_support::users::{InMemoryUsers, record};
use user_domain::confirmation::ConfirmationToken;
use user_domain::credential::TokenHash;
use user_domain::user::UserRecord;

use super::{ConfirmUser, ConfirmUserError, ConfirmUserHandler, ConfirmUserPorts};

const USER: &str = "8be90127-9840-4235-a6da-39b8debfb223";

#[derive(Debug)]
struct Digest;

impl TokenHash for Digest {
    fn digest(&self, token: &str) -> String {
        format!("digest-{token}")
    }

    fn matches(&self, candidate: &str, stored_hash: &str) -> bool {
        self.digest(candidate) == stored_hash
    }
}

fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(1_000_000))
        .unwrap()
}

fn stored(email: &str, expires_in: u64) -> ConfirmationToken {
    ConfirmationToken {
        token_hash: "digest-secret".to_owned(),
        user_id: Uuid::parse(USER).unwrap(),
        email: email.to_owned(),
        times_sent: 1,
        allowed_to_send_after: now(),
        expires_at: now().checked_add(Duration::from_secs(expires_in)).unwrap(),
    }
}

fn unconfirmed() -> UserRecord {
    UserRecord {
        confirmed: false,
        ..record(USER, "a@b.co")
    }
}

fn handler(users: InMemoryUsers, confirmations: &Arc<InMemoryConfirmations>) -> ConfirmUserHandler {
    ConfirmUserHandler::new(
        ConfirmUserPorts {
            users: Arc::new(users),
            confirmations: Arc::<InMemoryConfirmations>::clone(confirmations),
            token_hash: Arc::new(Digest),
            clock: Arc::new(FakeClock::at(now())),
            ids: Arc::new(SequenceUuidGenerator::starting_at(100)),
        },
        "user.events.v1".to_owned(),
    )
}

fn command() -> ConfirmUser {
    ConfirmUser {
        token: "secret".to_owned(),
    }
}

#[test]
fn the_command_has_its_bus_name_and_hides_the_token() {
    assert_eq!(ConfirmUser::NAME, "ConfirmUser");
    assert!(!format!("{:?}", command()).contains("secret"));
}

#[tokio::test]
async fn a_valid_token_confirms_the_account_and_is_consumed_with_its_events() {
    let confirmations = Arc::new(InMemoryConfirmations::new().with(stored("a@b.co", 60)));
    let handler = handler(InMemoryUsers::new().with(unconfirmed()), &confirmations);

    handler.handle(command()).await.unwrap();

    let [consumed] = confirmations.consumed().try_into().unwrap();
    assert_eq!(consumed.user_id, Uuid::parse(USER).unwrap());
    assert!(consumed.confirmed);
    let kinds: Vec<&str> = consumed
        .outbox
        .iter()
        .map(|(_, kind, _)| kind.as_str())
        .collect();
    assert_eq!(kinds, ["user.confirmed", "user.updated"]);
    assert!(
        consumed
            .outbox
            .iter()
            .all(|(topic, _, _)| topic == "user.events.v1")
    );
    let (_, _, confirmed_payload) = &consumed.outbox[0];
    assert!(confirmed_payload.contains(&format!("\"userId\":\"{USER}\"")));
    let (_, _, updated_payload) = &consumed.outbox[1];
    assert!(updated_payload.contains("\"fullNameChanged\":false"));
    for (_, _, payload) in &consumed.outbox {
        assert!(!payload.contains("a@b.co"));
        assert!(!payload.contains("secret"));
    }
    assert!(confirmations.token("digest-secret").is_none());
}

#[tokio::test]
async fn the_second_use_of_a_token_finds_nothing() {
    let confirmations = Arc::new(InMemoryConfirmations::new().with(stored("a@b.co", 60)));
    let handler = handler(InMemoryUsers::new().with(unconfirmed()), &confirmations);
    handler.handle(command()).await.unwrap();

    let error = handler.handle(command()).await.unwrap_err();

    assert_eq!(error, ConfirmUserError::TokenNotFound);
    assert_eq!(confirmations.consumed().len(), 1);
}

#[tokio::test]
async fn an_unknown_token_changes_nothing() {
    let confirmations = Arc::new(InMemoryConfirmations::new());
    let handler = handler(InMemoryUsers::new().with(unconfirmed()), &confirmations);

    let error = handler.handle(command()).await.unwrap_err();

    assert_eq!(error, ConfirmUserError::TokenNotFound);
    assert_eq!(confirmations.consumed().len(), 0);
}

#[tokio::test]
async fn a_token_that_lost_the_race_to_another_request_is_not_found() {
    // The token is live when it is read, but the store no longer has it when it is consumed.
    #[derive(Debug)]
    struct Racing(InMemoryConfirmations);

    #[async_trait::async_trait]
    impl user_domain::confirmation::ConfirmationStore for Racing {
        async fn find_by_hash(
            &self,
            token_hash: &str,
        ) -> Result<Option<ConfirmationToken>, user_domain::user::UserRepositoryError> {
            self.0.find_by_hash(token_hash).await
        }

        async fn find_by_user(
            &self,
            user_id: Uuid,
        ) -> Result<Option<ConfirmationToken>, user_domain::user::UserRepositoryError> {
            self.0.find_by_user(user_id).await
        }

        async fn consume(
            &self,
            _consumption: &user_domain::confirmation::Consumption,
        ) -> Result<bool, user_domain::user::UserRepositoryError> {
            Ok(false)
        }

        async fn replace(
            &self,
            replacement: &user_domain::confirmation::Replacement,
        ) -> Result<bool, user_domain::user::UserRepositoryError> {
            self.0.replace(replacement).await
        }
    }

    let handler = ConfirmUserHandler::new(
        ConfirmUserPorts {
            users: Arc::new(InMemoryUsers::new().with(unconfirmed())),
            confirmations: Arc::new(Racing(
                InMemoryConfirmations::new().with(stored("a@b.co", 60)),
            )),
            token_hash: Arc::new(Digest),
            clock: Arc::new(FakeClock::at(now())),
            ids: Arc::new(SequenceUuidGenerator::starting_at(100)),
        },
        "user.events.v1".to_owned(),
    );

    assert_eq!(
        handler.handle(command()).await.unwrap_err(),
        ConfirmUserError::TokenNotFound
    );
}

#[tokio::test]
async fn an_expired_token_changes_nothing() {
    let confirmations = Arc::new(InMemoryConfirmations::new().with(stored("a@b.co", 0)));
    let handler = handler(InMemoryUsers::new().with(unconfirmed()), &confirmations);

    assert_eq!(
        handler.handle(command()).await.unwrap_err(),
        ConfirmUserError::TokenNotFound
    );
    assert_eq!(confirmations.consumed().len(), 0);
}

#[tokio::test]
async fn a_token_issued_for_an_address_the_account_left_changes_nothing() {
    let confirmations = Arc::new(InMemoryConfirmations::new().with(stored("old@b.co", 60)));
    let handler = handler(InMemoryUsers::new().with(unconfirmed()), &confirmations);

    assert_eq!(
        handler.handle(command()).await.unwrap_err(),
        ConfirmUserError::TokenNotFound
    );
    assert_eq!(confirmations.consumed().len(), 0);
}

#[tokio::test]
async fn a_failing_store_is_reported() {
    let confirmations = Arc::new(InMemoryConfirmations::failing());
    let handler = handler(InMemoryUsers::new().with(unconfirmed()), &confirmations);

    assert!(matches!(
        handler.handle(command()).await.unwrap_err(),
        ConfirmUserError::Store(_)
    ));
}

#[tokio::test]
async fn an_event_that_cannot_be_written_confirms_nothing() {
    let before_1970 = SystemTime::UNIX_EPOCH - Duration::from_secs(1);
    let confirmations = Arc::new(InMemoryConfirmations::new().with(stored("a@b.co", 60)));
    let handler = ConfirmUserHandler::new(
        ConfirmUserPorts {
            users: Arc::new(InMemoryUsers::new().with(unconfirmed())),
            confirmations: Arc::<InMemoryConfirmations>::clone(&confirmations),
            token_hash: Arc::new(Digest),
            clock: Arc::new(FakeClock::at(before_1970)),
            ids: Arc::new(SequenceUuidGenerator::starting_at(100)),
        },
        "user.events.v1".to_owned(),
    );

    let error = handler.handle(command()).await.unwrap_err();

    assert!(matches!(error, ConfirmUserError::Event(_)));
    assert_eq!(confirmations.consumed().len(), 0);
}
