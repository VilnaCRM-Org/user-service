use std::sync::Arc;

use async_trait::async_trait;
use shared_domain::BoxError;
use user_domain::deletion::DeletionTransaction;
use user_domain::user::User;

use super::{UserDeletionCleanup, UserDeletionCleanups};

struct Named(&'static str);

impl std::fmt::Debug for Named {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

#[async_trait]
impl UserDeletionCleanup for Named {
    async fn cleanup(
        &self,
        _transaction: &mut dyn DeletionTransaction,
        _user: &User,
    ) -> Result<(), BoxError> {
        Ok(())
    }
}

#[test]
fn a_new_registry_has_no_cleanup() {
    assert!(UserDeletionCleanups::new().all().is_empty());
    assert!(UserDeletionCleanups::default().all().is_empty());
}

#[test]
fn the_cleanups_come_back_in_the_order_they_were_registered() {
    let cleanups = UserDeletionCleanups::new()
        .with(Arc::new(Named("first")))
        .with(Arc::new(Named("second")));

    let names: Vec<String> = cleanups
        .all()
        .iter()
        .map(|cleanup| format!("{cleanup:?}"))
        .collect();

    assert_eq!(names, ["first", "second"]);
}

#[test]
fn a_clone_of_the_registry_holds_the_same_cleanups() {
    let cleanups = UserDeletionCleanups::new().with(Arc::new(Named("only")));

    let copy = cleanups.clone();

    assert_eq!(copy.all().len(), 1);
    assert_eq!(cleanups.all().len(), 1);
}
