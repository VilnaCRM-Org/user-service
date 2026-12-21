use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use shared_domain::Uuid;
use shared_domain::port::kv::KeyValueStore;
use test_support::clock::FakeClock;
use test_support::kv::FakeKeyValueStore;
use test_support::log::LogRecorder;
use tracing::Level;
use user_domain::user::{
    SavedUser, User, UserColumn, UserRecord, UserRepository, UserRepositoryError,
};

use super::entry::CachedUser;
use super::keys::{email_key, id_key};
use super::{CachedUserReads, CachedUserRepository};

const ID: u128 = 7;

fn id() -> Uuid {
    Uuid::from_uuid(uuid::Uuid::from_u128(ID))
}

fn record(email: &str) -> UserRecord {
    UserRecord {
        id: id(),
        email: email.to_owned(),
        initials: "AB".to_owned(),
        password_hash: "hash".to_owned(),
        confirmed: true,
        two_factor_enabled: false,
        two_factor_secret: None,
        last_accepted_totp_timestep: None,
        has_password: Some(true),
        pending_email: None,
        avatar_key: None,
    }
}

fn user(email: &str) -> User {
    User::restore(record(email))
}

/// A repository over one row that counts the reads that reach it.
#[derive(Debug, Default)]
struct FakeUsers {
    row: Mutex<Option<UserRecord>>,
    reads: AtomicUsize,
    previous_email: Mutex<Option<String>>,
    fail_writes: bool,
}

impl FakeUsers {
    fn holding(email: &str) -> Arc<Self> {
        Arc::new(Self {
            row: Mutex::new(Some(record(email))),
            ..Self::default()
        })
    }

    fn empty() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn rejecting_writes() -> Arc<Self> {
        Arc::new(Self {
            fail_writes: true,
            ..Self::default()
        })
    }

    fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }

    fn remove_row(&self) {
        *self.row.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn row(&self) -> Option<User> {
        self.row
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .map(User::restore)
    }
}

#[async_trait]
impl UserRepository for FakeUsers {
    async fn save(&self, user: &User) -> Result<SavedUser, UserRepositoryError> {
        if self.fail_writes {
            return Err(UserRepositoryError::DuplicateEmail {
                email: user.email().to_owned(),
            });
        }
        *self.row.lock().unwrap_or_else(PoisonError::into_inner) = Some(user.record().clone());
        Ok(SavedUser {
            previous_email: self
                .previous_email
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
        })
    }

    async fn update_column(
        &self,
        user: &User,
        column: UserColumn<'_>,
    ) -> Result<(), UserRepositoryError> {
        if self.fail_writes {
            return Err(UserRepositoryError::Unavailable);
        }
        if let Some(row) = self
            .row
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
        {
            match column {
                UserColumn::AvatarKey => row.avatar_key = user.record().avatar_key.clone(),
                UserColumn::PasswordHash { .. } => {
                    row.password_hash = user.password_hash().to_owned();
                }
                UserColumn::TwoFactorSecret => {
                    row.two_factor_secret = user.record().two_factor_secret.clone();
                }
            }
        }
        Ok(())
    }

    async fn delete(&self, _user: &User) -> Result<(), UserRepositoryError> {
        if self.fail_writes {
            return Err(UserRepositoryError::Unavailable);
        }
        self.remove_row();
        Ok(())
    }

    async fn find_by_id(&self, _id: &str) -> Result<Option<User>, UserRepositoryError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        Ok(self.row())
    }

    async fn find_by_email(&self, _email: &str) -> Result<Option<User>, UserRepositoryError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        Ok(self.row())
    }

    async fn find_by_email_case_insensitive(
        &self,
        _email: &str,
    ) -> Result<Vec<User>, UserRepositoryError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        Ok(self.row().into_iter().collect())
    }

    async fn find_by_emails(&self, _emails: &[String]) -> Result<Vec<User>, UserRepositoryError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        Ok(self.row().into_iter().collect())
    }
}

struct Fixture {
    clock: Arc<FakeClock>,
    store: Arc<FakeKeyValueStore>,
    users: Arc<FakeUsers>,
    cached: CachedUserRepository,
    reads: CachedUserReads,
}

fn fixture(users: Arc<FakeUsers>) -> Fixture {
    let clock = Arc::new(FakeClock::at(
        SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_hours(498_514))
            .unwrap(),
    ));
    let store = Arc::new(FakeKeyValueStore::new(Arc::<FakeClock>::clone(&clock)));
    let inner: Arc<dyn UserRepository> = Arc::<FakeUsers>::clone(&users);
    let port: Arc<dyn KeyValueStore> = Arc::<FakeKeyValueStore>::clone(&store);
    let cached = CachedUserRepository::new(Arc::clone(&inner), port);
    let reads = cached.reading(inner);
    Fixture {
        clock,
        store,
        users,
        cached,
        reads,
    }
}

fn down() -> Fixture {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    let store = Arc::new(FakeKeyValueStore::failing(Arc::<FakeClock>::clone(&clock)));
    let users = FakeUsers::holding("a@example.com");
    let inner: Arc<dyn UserRepository> = Arc::<FakeUsers>::clone(&users);
    let port: Arc<dyn KeyValueStore> = Arc::<FakeKeyValueStore>::clone(&store);
    let cached = CachedUserRepository::new(Arc::clone(&inner), port);
    let reads = cached.reading(inner);
    Fixture {
        clock,
        store,
        users,
        cached,
        reads,
    }
}

async fn is_cached(store: &FakeKeyValueStore, key: &str) -> bool {
    store.get(key).await.unwrap().is_some()
}

#[tokio::test]
async fn a_read_by_id_fills_the_key_and_the_next_read_skips_the_database() {
    let f = fixture(FakeUsers::holding("a@example.com"));

    let first = f.reads.find_by_id(&id().to_string()).await.unwrap();
    f.users.remove_row();
    let second = f.reads.find_by_id(&id().to_string()).await.unwrap();

    assert_eq!(first.unwrap().email(), "a@example.com");
    assert_eq!(second.unwrap().email(), "a@example.com");
    assert_eq!(f.users.reads(), 1);
    assert!(is_cached(&f.store, &id_key(id())).await);
}

#[tokio::test]
async fn the_id_key_lives_for_600_seconds() {
    let f = fixture(FakeUsers::holding("a@example.com"));
    f.reads.find_by_id(&id().to_string()).await.unwrap();

    f.clock.advance(Duration::from_secs(599));
    assert!(is_cached(&f.store, &id_key(id())).await);
    f.clock.advance(Duration::from_secs(2));
    assert!(!is_cached(&f.store, &id_key(id())).await);
}

#[tokio::test]
async fn a_read_by_email_fills_the_key_for_300_seconds() {
    let f = fixture(FakeUsers::holding("a@example.com"));

    let first = f.reads.find_by_email("a@example.com").await.unwrap();
    f.users.remove_row();
    let second = f.reads.find_by_email("A@Example.com").await.unwrap();

    assert!(first.is_some());
    assert!(second.is_some());
    assert_eq!(f.users.reads(), 1);
    f.clock.advance(Duration::from_secs(299));
    assert!(is_cached(&f.store, &email_key("a@example.com")).await);
    f.clock.advance(Duration::from_secs(2));
    assert!(!is_cached(&f.store, &email_key("a@example.com")).await);
}

#[tokio::test]
async fn a_malformed_id_is_not_found_without_a_query_or_a_key() {
    let f = fixture(FakeUsers::holding("a@example.com"));

    let found = f.reads.find_by_id("not-a-uuid").await.unwrap();

    assert!(found.is_none());
    assert_eq!(f.users.reads(), 0);
}

#[tokio::test]
async fn a_user_that_does_not_exist_is_not_cached() {
    let f = fixture(FakeUsers::empty());

    assert!(
        f.reads
            .find_by_id(&id().to_string())
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        f.reads
            .find_by_email("a@example.com")
            .await
            .unwrap()
            .is_none()
    );

    assert!(!is_cached(&f.store, &id_key(id())).await);
    assert!(!is_cached(&f.store, &email_key("a@example.com")).await);
}

#[tokio::test]
async fn a_save_forgets_the_id_the_address_and_the_previous_address() {
    let f = fixture(FakeUsers::holding("old@example.com"));
    *f.users.previous_email.lock().unwrap() = Some("old@example.com".to_owned());
    f.reads.find_by_id(&id().to_string()).await.unwrap();
    f.reads.find_by_email("old@example.com").await.unwrap();
    f.store
        .set(&email_key("new@example.com"), "{}", Duration::from_secs(60))
        .await
        .unwrap();

    let saved = f.cached.save(&user("new@example.com")).await.unwrap();

    assert_eq!(saved.previous_email.as_deref(), Some("old@example.com"));
    assert!(!is_cached(&f.store, &id_key(id())).await);
    assert!(!is_cached(&f.store, &email_key("old@example.com")).await);
    assert!(!is_cached(&f.store, &email_key("new@example.com")).await);
}

#[tokio::test]
async fn a_delete_forgets_the_id_and_the_address() {
    let f = fixture(FakeUsers::holding("a@example.com"));
    f.reads.find_by_id(&id().to_string()).await.unwrap();
    f.reads.find_by_email("a@example.com").await.unwrap();

    f.cached.delete(&user("a@example.com")).await.unwrap();

    assert!(!is_cached(&f.store, &id_key(id())).await);
    assert!(!is_cached(&f.store, &email_key("a@example.com")).await);
    assert!(f.users.row().is_none());
}

#[tokio::test]
async fn a_column_update_writes_through_and_forgets_the_id_and_the_address() {
    let f = fixture(FakeUsers::holding("a@example.com"));
    f.reads.find_by_id(&id().to_string()).await.unwrap();
    f.reads.find_by_email("a@example.com").await.unwrap();

    f.cached
        .update_column(&user("a@example.com"), UserColumn::AvatarKey)
        .await
        .unwrap();

    assert!(!is_cached(&f.store, &id_key(id())).await);
    assert!(!is_cached(&f.store, &email_key("a@example.com")).await);
    assert!(f.users.row().is_some());
}

#[tokio::test]
async fn a_failed_column_update_keeps_the_cache() {
    let f = fixture(FakeUsers::rejecting_writes());
    f.store
        .set(&id_key(id()), "{}", Duration::from_secs(60))
        .await
        .unwrap();

    let updated = f
        .cached
        .update_column(&user("a@example.com"), UserColumn::TwoFactorSecret)
        .await;

    assert_eq!(updated.unwrap_err(), UserRepositoryError::Unavailable);
    assert!(is_cached(&f.store, &id_key(id())).await);
}

#[tokio::test]
async fn a_failed_write_keeps_the_cache() {
    let f = fixture(FakeUsers::rejecting_writes());
    f.store
        .set(&id_key(id()), "{}", Duration::from_secs(60))
        .await
        .unwrap();

    let saved = f.cached.save(&user("a@example.com")).await;
    let deleted = f.cached.delete(&user("a@example.com")).await;

    assert_eq!(
        saved.unwrap_err(),
        UserRepositoryError::DuplicateEmail {
            email: "a@example.com".to_owned()
        }
    );
    assert_eq!(deleted.unwrap_err(), UserRepositoryError::Unavailable);
    assert!(is_cached(&f.store, &id_key(id())).await);
}

#[tokio::test]
async fn an_unreadable_entry_is_removed_and_the_database_answers() {
    let f = fixture(FakeUsers::holding("a@example.com"));
    f.store
        .set(&id_key(id()), "garbage", Duration::from_secs(60))
        .await
        .unwrap();
    let (recorder, _guard) = LogRecorder::install();

    let found = f.reads.find_by_id(&id().to_string()).await.unwrap();

    assert_eq!(found.unwrap().email(), "a@example.com");
    assert_eq!(f.users.reads(), 1);
    assert_eq!(recorder.lines().len(), 1);
    assert_eq!(recorder.lines()[0].level, Level::WARN);
}

#[tokio::test]
async fn an_entry_of_another_address_is_removed_and_the_database_answers() {
    let f = fixture(FakeUsers::holding("a@example.com"));
    let other = CachedUser::encode(&user("other@example.com"));
    f.store
        .set(&email_key("a@example.com"), &other, Duration::from_secs(60))
        .await
        .unwrap();

    let found = f.reads.find_by_email("a@example.com").await.unwrap();

    assert_eq!(found.unwrap().email(), "a@example.com");
    assert_eq!(f.users.reads(), 1);
}

#[tokio::test]
async fn when_valkey_is_down_the_database_answers_and_a_warning_is_logged() {
    let f = down();
    let (recorder, _guard) = LogRecorder::install();

    let by_id = f.reads.find_by_id(&id().to_string()).await.unwrap();
    let by_email = f.reads.find_by_email("a@example.com").await.unwrap();

    assert!(by_id.is_some());
    assert!(by_email.is_some());
    assert_eq!(f.users.reads(), 2);
    let lines = recorder.lines();
    assert_ne!(lines.len(), 0);
    assert!(lines.iter().all(|line| line.level == Level::WARN));
    assert_eq!(lines[0].field("key_family"), Some("user"));
}

#[tokio::test]
async fn when_valkey_is_down_a_write_still_succeeds() {
    let f = down();
    let (recorder, _guard) = LogRecorder::install();

    f.cached.save(&user("a@example.com")).await.unwrap();
    f.cached.delete(&user("a@example.com")).await.unwrap();

    assert_ne!(recorder.lines().len(), 0);
}

#[tokio::test]
async fn the_lookups_without_a_key_go_straight_to_the_database() {
    let f = fixture(FakeUsers::holding("a@example.com"));

    let any_case = f
        .cached
        .find_by_email_case_insensitive("A@example.com")
        .await
        .unwrap();
    let many = f
        .cached
        .find_by_emails(&["a@example.com".to_owned()])
        .await
        .unwrap();

    assert_eq!(any_case.len(), 1);
    assert_eq!(many.len(), 1);
    assert_eq!(f.users.reads(), 2);
    assert_eq!(
        f.reads
            .find_by_email_case_insensitive("a@example.com")
            .await
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        f.reads
            .find_by_emails(&["a@example.com".to_owned()])
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn the_credential_reads_never_touch_the_cache() {
    let f = fixture(FakeUsers::holding("a@example.com"));
    let mut forged = record("a@example.com");
    forged.password_hash = "forged".to_owned();
    f.store
        .set(
            &id_key(id()),
            &CachedUser::encode(&User::restore(forged.clone())),
            Duration::from_secs(60),
        )
        .await
        .unwrap();
    f.store
        .set(
            &email_key("a@example.com"),
            &CachedUser::encode(&User::restore(forged)),
            Duration::from_secs(60),
        )
        .await
        .unwrap();

    let by_id = f.cached.find_by_id(&id().to_string()).await.unwrap();
    let by_email = f.cached.find_by_email("a@example.com").await.unwrap();

    assert_eq!(by_id.unwrap().record().password_hash, "hash");
    assert_eq!(by_email.unwrap().record().password_hash, "hash");
    assert_eq!(f.users.reads(), 2);
}

#[tokio::test]
async fn a_cached_user_carries_no_credential_and_the_stored_entry_neither() {
    let f = fixture(FakeUsers::holding("a@example.com"));

    f.reads.find_by_id(&id().to_string()).await.unwrap();
    let second = f
        .reads
        .find_by_id(&id().to_string())
        .await
        .unwrap()
        .unwrap();
    let text = f.store.get(&id_key(id())).await.unwrap().unwrap();

    assert_eq!(second.record().password_hash, "");
    assert!(!text.contains("hash"));
}

#[tokio::test]
async fn the_cached_reads_refuse_a_write() {
    let f = fixture(FakeUsers::holding("a@example.com"));

    let saved = f.reads.save(&user("a@example.com")).await;
    let deleted = f.reads.delete(&user("a@example.com")).await;
    let updated = f
        .reads
        .update_column(&user("a@example.com"), UserColumn::AvatarKey)
        .await;

    assert_eq!(saved.unwrap_err(), UserRepositoryError::Unavailable);
    assert_eq!(deleted.unwrap_err(), UserRepositoryError::Unavailable);
    assert_eq!(updated.unwrap_err(), UserRepositoryError::Unavailable);
    assert!(f.users.row().is_some());
}
