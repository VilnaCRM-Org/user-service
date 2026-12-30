use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use async_trait::async_trait;
use shared_domain::{Command as _, CommandHandler as _, Counter, Label, Metrics, Uuid};
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::{InMemoryUsers, record};
use user_domain::confirmation::{MailedWriteError, Registration, RegistrationStore};
use user_domain::credential::{HashingFailed, PasswordHasher, TokenGenerator, TokenHash};
use user_domain::user::{Initials, Password, UserRepositoryError};

use super::{BatchOutcome, CreateUserBatch, CreateUserBatchHandler};
use crate::command::create_user::{
    CreateUser, CreateUserError, CreateUserHandler, CreateUserPorts, CreateUserSettings,
};
use crate::query::get_user::AvatarUrls;

/// What the store was asked to keep for one registration: the address, the outbox rows and the
/// mails.
type Stored = (String, usize, usize);

#[derive(Debug, Default)]
struct Store {
    batches: Mutex<Vec<Vec<Stored>>>,
    answer: Option<UserRepositoryError>,
}

#[async_trait]
impl RegistrationStore for Store {
    async fn register(&self, _registration: &Registration) -> Result<(), MailedWriteError> {
        Ok(())
    }

    async fn register_all(&self, registrations: &[Registration]) -> Result<(), MailedWriteError> {
        if let Some(error) = &self.answer {
            return Err(error.clone().into());
        }
        self.batches
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(
                registrations
                    .iter()
                    .map(|one| {
                        (
                            one.user.email().to_owned(),
                            one.outbox.len(),
                            one.mails.len(),
                        )
                    })
                    .collect(),
            );
        Ok(())
    }
}

#[derive(Debug)]
struct Hasher {
    fails: bool,
}

#[async_trait]
impl PasswordHasher for Hasher {
    async fn hash(&self, plain_password: &str) -> Result<String, HashingFailed> {
        if self.fails {
            Err(HashingFailed {
                reason: "no".to_owned(),
            })
        } else {
            Ok(format!("hashed:{plain_password}"))
        }
    }

    async fn verify(&self, hash: &str, plain_password: &str) -> Result<bool, HashingFailed> {
        Ok(hash == format!("hashed:{plain_password}"))
    }

    fn needs_rehash(&self, _hash: &str) -> bool {
        false
    }
}

#[derive(Debug)]
struct Tokens;

impl TokenGenerator for Tokens {
    fn generate(&self, byte_length: usize) -> String {
        "ab".repeat(byte_length)
    }

    fn generate_url_safe(&self, byte_length: usize) -> String {
        "ab".repeat(byte_length)
    }
}

impl TokenHash for Tokens {
    fn digest(&self, token: &str) -> String {
        format!("digest-of-{}", token.len())
    }

    fn matches(&self, candidate: &str, stored_hash: &str) -> bool {
        self.digest(candidate) == stored_hash
    }
}

#[derive(Debug, Default)]
struct Counting(Mutex<usize>);

impl Metrics for Counting {
    fn increment(&self, counter: Counter, _labels: &[(Label, &str)]) {
        assert_eq!(counter, Counter::UsersRegistered);
        let mut count = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *count = count.saturating_add(1);
    }

    fn set(&self, _gauge: shared_domain::Gauge, _value: f64) {}

    fn observe(
        &self,
        _histogram: shared_domain::Histogram,
        _labels: &[(Label, &str)],
        _value: f64,
    ) {
    }
}

struct Fixture {
    handler: CreateUserBatchHandler,
    store: Arc<Store>,
    metrics: Arc<Counting>,
}

fn fixture(users: InMemoryUsers, store: Store, hashes: bool) -> Fixture {
    let store = Arc::new(store);
    let metrics = Arc::new(Counting::default());
    let single = CreateUserHandler::new(
        CreateUserPorts {
            users: Arc::new(users),
            registrations: Arc::<Store>::clone(&store),
            hasher: Arc::new(Hasher { fails: !hashes }),
            tokens: Arc::new(Tokens),
            token_hash: Arc::new(Tokens),
            clock: Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH)),
            ids: Arc::new(SequenceUuidGenerator::starting_at(100)),
            metrics: Arc::<Counting>::clone(&metrics),
        },
        CreateUserSettings {
            frontend_base_url: "https://app.example.com".to_owned(),
            events_topic: "user.events.v1".to_owned(),
            privacy_versions: Vec::new(),
        },
    );
    Fixture {
        handler: CreateUserBatchHandler::new(
            single,
            AvatarUrls::new("https://cdn.example.com", ""),
        ),
        store,
        metrics,
    }
}

fn working() -> Fixture {
    fixture(InMemoryUsers::new(), Store::default(), true)
}

fn user(number: u32, email: &str) -> CreateUser {
    CreateUser::new(
        Uuid::parse(&format!("00000000-0000-0000-0000-{number:012}")).unwrap(),
        email,
        Initials::parse("Ann Lee").unwrap(),
        Password::parse("passWORD1").unwrap(),
    )
}

fn batch(users: Vec<CreateUser>) -> (CreateUserBatch, BatchOutcome) {
    let outcome = BatchOutcome::new();
    (
        CreateUserBatch {
            users,
            outcome: outcome.clone(),
        },
        outcome,
    )
}

#[test]
fn the_command_has_its_bus_name() {
    assert_eq!(CreateUserBatch::NAME, "CreateUserBatch");
}

#[test]
fn an_outcome_holds_nothing_until_the_handler_puts_the_accounts() {
    assert_eq!(BatchOutcome::new().take(), None);
}

#[tokio::test]
async fn every_account_is_stored_by_one_call_with_its_event_and_its_mail() {
    let fixture = working();
    let (command, outcome) = batch(vec![user(1, " A@B.Co"), user(2, "c@d.co")]);

    fixture.handler.handle(command).await.unwrap();

    let batches = fixture.store.batches.lock().unwrap().clone();
    assert_eq!(
        batches,
        vec![vec![
            ("a@b.co".to_owned(), 1, 1),
            ("c@d.co".to_owned(), 1, 1)
        ]]
    );
    let views = outcome.take().unwrap();
    assert_eq!(views.len(), 2);
    assert_eq!(views[0].email, "a@b.co");
    assert_eq!(views[1].id, "00000000-0000-0000-0000-000000000002");
    assert!(!views[1].confirmed);
    assert_eq!(*fixture.metrics.0.lock().unwrap(), 2);
}

#[tokio::test]
async fn an_existing_account_is_returned_in_its_place_without_an_event() {
    let users = InMemoryUsers::new().with(record("0192f1c0-0000-7000-8000-000000000009", "B@d.co"));
    let fixture = fixture(users, Store::default(), true);
    let (command, outcome) = batch(vec![user(1, "a@b.co"), user(2, "b@d.co")]);

    fixture.handler.handle(command).await.unwrap();

    let batches = fixture.store.batches.lock().unwrap().clone();
    assert_eq!(batches, vec![vec![("a@b.co".to_owned(), 1, 1)]]);
    let views = outcome.take().unwrap();
    assert_eq!(views[0].email, "a@b.co");
    assert_eq!(views[1].id, "0192f1c0-0000-7000-8000-000000000009");
    assert_eq!(views[1].email, "B@d.co");
    assert!(views[1].confirmed);
    assert_eq!(*fixture.metrics.0.lock().unwrap(), 1);
}

#[tokio::test]
async fn a_batch_of_existing_accounts_stores_nothing() {
    let users = InMemoryUsers::new().with(record("0192f1c0-0000-7000-8000-000000000009", "b@d.co"));
    let fixture = fixture(users, Store::default(), true);
    let (command, outcome) = batch(vec![user(2, "b@d.co")]);

    fixture.handler.handle(command).await.unwrap();

    assert!(fixture.store.batches.lock().unwrap().is_empty());
    assert_eq!(outcome.take().unwrap().len(), 1);
    assert_eq!(*fixture.metrics.0.lock().unwrap(), 0);
}

#[tokio::test]
async fn an_empty_batch_answers_an_empty_list_and_touches_nothing() {
    let fixture = fixture(InMemoryUsers::failing(), Store::default(), true);
    let (command, outcome) = batch(Vec::new());

    fixture.handler.handle(command).await.unwrap();

    assert_eq!(outcome.take(), Some(Vec::new()));
}

#[tokio::test]
async fn a_store_that_refuses_leaves_the_outcome_empty_and_counts_nothing() {
    let store = Store {
        answer: Some(UserRepositoryError::DuplicateEmail {
            email: "a@b.co".to_owned(),
        }),
        ..Store::default()
    };
    let fixture = fixture(InMemoryUsers::new(), store, true);
    let (command, outcome) = batch(vec![user(1, "a@b.co")]);

    let error = fixture.handler.handle(command).await.unwrap_err();

    assert_eq!(
        error,
        CreateUserError::DuplicateEmail {
            email: "a@b.co".to_owned()
        }
    );
    assert_eq!(outcome.take(), None);
    assert_eq!(*fixture.metrics.0.lock().unwrap(), 0);
}

#[tokio::test]
async fn a_failing_user_store_fails_before_any_hashing() {
    let fixture = fixture(InMemoryUsers::failing(), Store::default(), false);
    let (command, _outcome) = batch(vec![user(1, "a@b.co")]);

    let error = fixture.handler.handle(command).await.unwrap_err();

    assert_eq!(
        error,
        CreateUserError::Store(UserRepositoryError::Unavailable)
    );
}

#[tokio::test]
async fn a_password_that_cannot_be_hashed_stores_nothing() {
    let fixture = fixture(InMemoryUsers::new(), Store::default(), false);
    let (command, outcome) = batch(vec![user(1, "a@b.co")]);

    let error = fixture.handler.handle(command).await.unwrap_err();

    assert!(matches!(error, CreateUserError::Hashing(_)));
    assert!(fixture.store.batches.lock().unwrap().is_empty());
    assert_eq!(outcome.take(), None);
}
