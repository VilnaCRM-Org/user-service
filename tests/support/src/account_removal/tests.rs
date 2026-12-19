use std::sync::Arc;
use std::time::SystemTime;

use async_trait::async_trait;
use shared_domain::BoxError;
use user_domain::deletion::{
    AccountRemoval, AccountRemovalError, AccountRemover as _, DeletionTransaction,
    UserDeletionCleanup,
};
use user_domain::user::{User, UserRepository as _};

use super::{FakeAccountRemover, FakeTransaction};
use crate::block_on;
use crate::users::{InMemoryUsers, record};

const ID: &str = "8be90127-9840-4235-a6da-39b8debfb220";

#[derive(Debug)]
struct Noting(&'static str, bool);

#[async_trait]
impl UserDeletionCleanup for Noting {
    async fn cleanup(
        &self,
        transaction: &mut dyn DeletionTransaction,
        _user: &User,
    ) -> Result<(), BoxError> {
        let fake = transaction
            .as_any_mut()
            .downcast_mut::<FakeTransaction>()
            .ok_or("not the fake transaction")?;
        fake.notes.push(self.0.to_owned());
        if self.1 { Err("boom".into()) } else { Ok(()) }
    }
}

fn removal() -> AccountRemoval {
    AccountRemoval {
        user: User::restore(record(ID, "a@example.com")),
        revoked_at: SystemTime::UNIX_EPOCH,
        outbox: Vec::new(),
    }
}

#[test]
fn a_removal_runs_the_cleanups_then_removes_the_user() {
    let users = Arc::new(InMemoryUsers::new().with(record(ID, "a@example.com")));
    let remover = FakeAccountRemover::new(Arc::clone(&users));
    let cleanups: Vec<Arc<dyn UserDeletionCleanup>> = vec![
        Arc::new(Noting("one", false)),
        Arc::new(Noting("two", false)),
    ];

    block_on(remover.remove(&removal(), &cleanups)).unwrap();

    assert!(block_on(users.find_by_id(ID)).unwrap().is_none());
    let recorded = remover.removed();
    assert_eq!(recorded[0].user_id, ID);
    assert_eq!(recorded[0].notes, ["one", "two"]);
}

#[test]
fn a_failing_cleanup_keeps_the_user() {
    let users = Arc::new(InMemoryUsers::new().with(record(ID, "a@example.com")));
    let remover = FakeAccountRemover::new(Arc::clone(&users));
    let cleanups: Vec<Arc<dyn UserDeletionCleanup>> = vec![Arc::new(Noting("one", true))];

    let error = block_on(remover.remove(&removal(), &cleanups)).unwrap_err();

    assert!(matches!(error, AccountRemovalError::Cleanup(_)));
    assert!(block_on(users.find_by_id(ID)).unwrap().is_some());
    assert_eq!(remover.removed().len(), 0);
}

#[test]
fn an_unavailable_remover_changes_nothing() {
    let users = Arc::new(InMemoryUsers::new().with(record(ID, "a@example.com")));
    let remover = FakeAccountRemover::new(Arc::clone(&users)).unavailable();

    let error = block_on(remover.remove(&removal(), &[])).unwrap_err();

    assert!(matches!(error, AccountRemovalError::Unavailable));
    assert!(block_on(users.find_by_id(ID)).unwrap().is_some());
}

#[test]
fn a_failing_repository_makes_the_removal_unavailable() {
    let remover = FakeAccountRemover::new(Arc::new(InMemoryUsers::failing()));

    let error = block_on(remover.remove(&removal(), &[])).unwrap_err();

    assert!(matches!(error, AccountRemovalError::Unavailable));
}

#[test]
fn a_cleanup_written_for_another_transaction_fails_the_removal() {
    #[derive(Debug)]
    struct Foreign;

    #[async_trait]
    impl UserDeletionCleanup for Foreign {
        async fn cleanup(
            &self,
            transaction: &mut dyn DeletionTransaction,
            _user: &User,
        ) -> Result<(), BoxError> {
            transaction
                .as_any_mut()
                .downcast_mut::<String>()
                .map(|_| ())
                .ok_or_else(|| "foreign".into())
        }
    }
    let remover = FakeAccountRemover::new(Arc::new(InMemoryUsers::new()));
    let cleanups: Vec<Arc<dyn UserDeletionCleanup>> = vec![Arc::new(Foreign)];

    let error = block_on(remover.remove(&removal(), &cleanups)).unwrap_err();

    assert!(matches!(error, AccountRemovalError::Cleanup(_)));
}
