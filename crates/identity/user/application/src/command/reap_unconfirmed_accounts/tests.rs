use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use shared_domain::BoxError;
use test_support::account_removal::{FakeAccountRemover, FakeTransaction};
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::{InMemoryUsers, record};
use user_domain::deletion::{
    AccountRemoval, AccountRemovalError, AccountRemover, DeletionTransaction, UnconfirmedAccounts,
    UserDeletionCleanup,
};
use user_domain::user::{User, UserRepository as _, UserRepositoryError};

use super::{BATCH, ReapError, UnconfirmedAccountReaper, UnconfirmedAccountReaperPorts};
use crate::deletion::UserDeletionCleanups;

const TOPIC: &str = "user.events.v1";
const TTL: Duration = Duration::from_hours(24 * 30);

fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_hours(500_000))
        .unwrap()
}

fn ago(span: Duration) -> SystemTime {
    now().checked_sub(span).unwrap()
}

fn id(index: u32) -> String {
    format!("8be90127-9840-4235-a6da-{index:012x}")
}

/// The accounts of the tests, with the instant each one was created.
#[derive(Debug)]
struct Accounts {
    users: Arc<InMemoryUsers>,
    created: Vec<(String, SystemTime)>,
    failing: bool,
}

#[async_trait]
impl UnconfirmedAccounts for Accounts {
    async fn unconfirmed_before(
        &self,
        before: SystemTime,
        limit: u32,
    ) -> Result<Vec<User>, UserRepositoryError> {
        if self.failing {
            return Err(UserRepositoryError::Unavailable);
        }
        let mut found = Vec::new();
        for (id, created) in &self.created {
            let user = self.users.find_by_id(id).await?;
            if let Some(user) = user.filter(|user| !user.is_confirmed() && *created < before) {
                found.push(user);
            }
        }
        found.truncate(usize::try_from(limit).unwrap());
        Ok(found)
    }
}

/// Notes the user that a removal reaches it with.
#[derive(Debug)]
struct Noting;

#[async_trait]
impl UserDeletionCleanup for Noting {
    async fn cleanup(
        &self,
        transaction: &mut dyn DeletionTransaction,
        user: &User,
    ) -> Result<(), BoxError> {
        transaction
            .as_any_mut()
            .downcast_mut::<FakeTransaction>()
            .ok_or("not the fake transaction")?
            .notes
            .push(format!("cleaned {}", user.id()));
        Ok(())
    }
}

/// A cleanup that fails.
#[derive(Debug)]
struct Failing;

#[async_trait]
impl UserDeletionCleanup for Failing {
    async fn cleanup(
        &self,
        _transaction: &mut dyn DeletionTransaction,
        _user: &User,
    ) -> Result<(), BoxError> {
        Err("a cleanup failed".into())
    }
}

/// A remover that answers that every account is gone already.
#[derive(Debug, Default)]
struct GoneRemover {
    asked: Mutex<u32>,
}

#[async_trait]
impl AccountRemover for GoneRemover {
    async fn remove(
        &self,
        _removal: &AccountRemoval,
        _cleanups: &[Arc<dyn UserDeletionCleanup>],
    ) -> Result<(), AccountRemovalError> {
        {
            let mut asked = self.asked.lock().unwrap();
            *asked = asked.saturating_add(1);
        }
        Err(AccountRemovalError::Gone)
    }
}

struct Rig {
    reaper: UnconfirmedAccountReaper,
    users: Arc<InMemoryUsers>,
    remover: Arc<FakeAccountRemover>,
}

/// A rig over `accounts`: an index, whether it is confirmed and when it was created.
fn rig(accounts: &[(u32, bool, SystemTime)], cleanups: UserDeletionCleanups) -> Rig {
    let mut users = InMemoryUsers::new();
    for (index, confirmed, _created) in accounts {
        let mut row = record(&id(*index), &format!("user{index}@example.com"));
        row.confirmed = *confirmed;
        users = users.with(row);
    }
    let users = Arc::new(users);
    let remover = Arc::new(FakeAccountRemover::new(Arc::clone(&users)));
    let reaper = reaper_over(
        Arc::new(Accounts {
            users: Arc::clone(&users),
            created: accounts
                .iter()
                .map(|(index, _confirmed, created)| (id(*index), *created))
                .collect(),
            failing: false,
        }),
        Arc::<FakeAccountRemover>::clone(&remover),
        cleanups,
        now(),
    );
    Rig {
        reaper,
        users,
        remover,
    }
}

fn reaper_over(
    accounts: Arc<dyn UnconfirmedAccounts>,
    remover: Arc<dyn AccountRemover>,
    cleanups: UserDeletionCleanups,
    at: SystemTime,
) -> UnconfirmedAccountReaper {
    UnconfirmedAccountReaper::new(UnconfirmedAccountReaperPorts {
        accounts,
        remover,
        cleanups,
        clock: Arc::new(FakeClock::at(at)),
        ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
        events_topic: TOPIC.to_owned(),
    })
}

fn noting() -> UserDeletionCleanups {
    UserDeletionCleanups::new().with(Arc::new(Noting))
}

#[tokio::test]
async fn an_unconfirmed_account_past_the_ttl_is_removed_with_every_cleanup_and_its_event() {
    let rig = rig(&[(1, false, ago(TTL + Duration::from_secs(1)))], noting());

    let removed = rig.reaper.reap(now(), TTL).await.unwrap();

    assert_eq!(removed, 1);
    assert!(rig.users.find_by_id(&id(1)).await.unwrap().is_none());
    let all = rig.remover.removed();
    let [done] = all.as_slice() else {
        panic!("expected one removal, got {all:?}");
    };
    assert_eq!(done.user_id, id(1));
    assert_eq!(done.revoked_at, now());
    assert_eq!(done.notes, [format!("cleaned {}", id(1))]);
    let [message] = done.outbox.as_slice() else {
        panic!("expected one event, got {:?}", done.outbox);
    };
    assert_eq!(message.event_type, "user.deleted");
    assert_eq!(message.topic, TOPIC);
    assert_eq!(message.key, id(1));
    let payload: serde_json::Value = serde_json::from_str(&message.payload).unwrap();
    assert_eq!(payload["data"]["userId"], id(1));
    assert!(payload["data"]["avatarKey"].is_null());
    assert!(!message.payload.contains("example.com"));
}

#[tokio::test]
async fn the_event_of_a_removed_account_names_the_key_of_its_avatar() {
    let key = format!("{}.webp", "a".repeat(32));
    let mut row = record(&id(1), "user1@example.com");
    row.confirmed = false;
    row.avatar_key = Some(user_domain::user::AvatarKey::parse(&key).unwrap());
    let users = Arc::new(InMemoryUsers::new().with(row));
    let remover = Arc::new(FakeAccountRemover::new(Arc::clone(&users)));
    let reaper = reaper_over(
        Arc::new(Accounts {
            users: Arc::clone(&users),
            created: vec![(id(1), ago(TTL * 2))],
            failing: false,
        }),
        Arc::<FakeAccountRemover>::clone(&remover),
        UserDeletionCleanups::new(),
        now(),
    );

    assert_eq!(reaper.reap(now(), TTL).await.unwrap(), 1);

    let all = remover.removed();
    let [done] = all.as_slice() else {
        panic!("expected one removal, got {all:?}");
    };
    let [message] = done.outbox.as_slice() else {
        panic!("expected one event, got {:?}", done.outbox);
    };
    let payload: serde_json::Value = serde_json::from_str(&message.payload).unwrap();
    assert_eq!(payload["data"]["avatarKey"], key);
}

#[tokio::test]
async fn a_young_account_a_confirmed_account_and_an_account_at_the_ttl_stay() {
    let rig = rig(
        &[
            (
                1,
                false,
                ago(TTL.checked_sub(Duration::from_secs(1)).unwrap()),
            ),
            (2, true, ago(TTL * 3)),
            (3, false, ago(TTL)),
        ],
        noting(),
    );

    let removed = rig.reaper.reap(now(), TTL).await.unwrap();

    assert_eq!(removed, 0);
    assert_eq!(rig.remover.removed().len(), 0);
    for index in 1..=3 {
        assert!(rig.users.find_by_id(&id(index)).await.unwrap().is_some());
    }
}

#[tokio::test]
async fn only_the_old_unconfirmed_accounts_of_a_mixed_set_are_removed() {
    let rig = rig(
        &[
            (1, false, ago(TTL * 2)),
            (2, true, ago(TTL * 2)),
            (3, false, ago(Duration::from_secs(60))),
            (4, false, ago(TTL * 4)),
        ],
        noting(),
    );

    let removed = rig.reaper.reap(now(), TTL).await.unwrap();

    assert_eq!(removed, 2);
    assert!(rig.users.find_by_id(&id(1)).await.unwrap().is_none());
    assert!(rig.users.find_by_id(&id(4)).await.unwrap().is_none());
    assert!(rig.users.find_by_id(&id(2)).await.unwrap().is_some());
    assert!(rig.users.find_by_id(&id(3)).await.unwrap().is_some());
}

#[tokio::test]
async fn more_accounts_than_one_batch_are_all_removed() {
    let count = BATCH + 50;
    let accounts: Vec<_> = (1..=count)
        .map(|index| (index, false, ago(TTL * 2)))
        .collect();
    let rig = rig(&accounts, UserDeletionCleanups::new());

    let removed = rig.reaper.reap(now(), TTL).await.unwrap();

    assert_eq!(removed, u64::from(count));
    assert_eq!(rig.remover.removed().len(), usize::try_from(count).unwrap());
}

#[tokio::test]
async fn exactly_one_full_batch_asks_once_more_and_ends_on_an_empty_answer() {
    let accounts: Vec<_> = (1..=BATCH)
        .map(|index| (index, false, ago(TTL * 2)))
        .collect();
    let rig = rig(&accounts, UserDeletionCleanups::new());

    assert_eq!(rig.reaper.reap(now(), TTL).await.unwrap(), u64::from(BATCH));
}

#[tokio::test]
async fn a_ttl_longer_than_the_clock_reaches_back_removes_nothing() {
    let rig = rig(&[(1, false, SystemTime::UNIX_EPOCH)], noting());

    let removed = rig
        .reaper
        .reap(now(), Duration::from_hours(24 * 365 * 100_000))
        .await
        .unwrap();

    assert_eq!(removed, 0);
}

#[tokio::test]
async fn an_account_that_another_request_removed_first_is_not_counted() {
    let users = Arc::new(InMemoryUsers::new().with({
        let mut row = record(&id(1), "gone@example.com");
        row.confirmed = false;
        row
    }));
    let gone = Arc::new(GoneRemover::default());
    let reaper = reaper_over(
        Arc::new(Accounts {
            users: Arc::clone(&users),
            created: vec![(id(1), ago(TTL * 2))],
            failing: false,
        }),
        Arc::<GoneRemover>::clone(&gone),
        UserDeletionCleanups::new(),
        now(),
    );
    // The double answers "gone" and leaves the row, so a second query would find it again: the
    // run must stop on the short batch and not ask forever.
    let removed = reaper.reap(now(), TTL).await.unwrap();

    assert_eq!(removed, 0);
    assert_eq!(*gone.asked.lock().unwrap(), 1);
}

#[tokio::test]
async fn an_unavailable_remover_stops_the_run() {
    let users = Arc::new(InMemoryUsers::new().with({
        let mut row = record(&id(1), "a@example.com");
        row.confirmed = false;
        row
    }));
    let reaper = reaper_over(
        Arc::new(Accounts {
            users: Arc::clone(&users),
            created: vec![(id(1), ago(TTL * 2))],
            failing: false,
        }),
        Arc::new(FakeAccountRemover::new(Arc::clone(&users)).unavailable()),
        UserDeletionCleanups::new(),
        now(),
    );

    let error = reaper.reap(now(), TTL).await.unwrap_err();

    assert!(matches!(
        error,
        ReapError::Removal(AccountRemovalError::Unavailable)
    ));
    assert!(users.find_by_id(&id(1)).await.unwrap().is_some());
}

#[tokio::test]
async fn a_failing_cleanup_keeps_the_account_and_stops_the_run() {
    let rig = rig(
        &[(1, false, ago(TTL * 2)), (2, false, ago(TTL * 2))],
        UserDeletionCleanups::new().with(Arc::new(Failing)),
    );

    let error = rig.reaper.reap(now(), TTL).await.unwrap_err();

    assert!(matches!(
        error,
        ReapError::Removal(AccountRemovalError::Cleanup(_))
    ));
    assert!(rig.users.find_by_id(&id(1)).await.unwrap().is_some());
    assert!(rig.users.find_by_id(&id(2)).await.unwrap().is_some());
}

#[tokio::test]
async fn a_user_store_that_cannot_answer_fails_the_run() {
    let users = Arc::new(InMemoryUsers::new());
    let reaper = reaper_over(
        Arc::new(Accounts {
            users: Arc::clone(&users),
            created: Vec::new(),
            failing: true,
        }),
        Arc::new(FakeAccountRemover::new(users)),
        UserDeletionCleanups::new(),
        now(),
    );

    let error = reaper.reap(now(), TTL).await.unwrap_err();

    assert!(matches!(
        error,
        ReapError::Users(UserRepositoryError::Unavailable)
    ));
}

#[tokio::test]
async fn an_event_that_cannot_be_written_fails_the_run_before_anything_is_removed() {
    let mut rig = rig(&[(1, false, ago(TTL * 2))], noting());
    rig.reaper = reaper_over(
        Arc::new(Accounts {
            users: Arc::clone(&rig.users),
            created: vec![(id(1), ago(TTL * 2))],
            failing: false,
        }),
        Arc::<FakeAccountRemover>::clone(&rig.remover),
        noting(),
        SystemTime::UNIX_EPOCH
            .checked_sub(Duration::from_hours(24))
            .unwrap(),
    );

    let error = rig.reaper.reap(now(), TTL).await.unwrap_err();

    assert!(matches!(error, ReapError::Event(_)));
    assert_eq!(rig.remover.removed().len(), 0);
}

#[test]
fn the_errors_say_what_failed() {
    assert_eq!(
        ReapError::Users(UserRepositoryError::Unavailable).to_string(),
        "the user store is unavailable"
    );
    assert_eq!(
        ReapError::Removal(AccountRemovalError::Unavailable).to_string(),
        "an account could not be removed"
    );
}
