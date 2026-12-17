use std::any::Any;

use shared_domain::{Classified as _, ErrorClass};

use super::{AccountRemovalError, DeletionTransaction, REVOCATION_REASON};
use crate::session::RevocationReason;

struct Transaction(u8);

impl DeletionTransaction for Transaction {
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[test]
fn a_cleanup_reaches_the_concrete_transaction_of_its_adapter() {
    let mut transaction = Transaction(7);
    let erased: &mut dyn DeletionTransaction = &mut transaction;

    let concrete = erased.as_any_mut().downcast_mut::<Transaction>().unwrap();

    assert_eq!(concrete.0, 7);
}

#[test]
fn a_cleanup_of_another_adapter_does_not_find_its_transaction() {
    let mut transaction = Transaction(7);
    let erased: &mut dyn DeletionTransaction = &mut transaction;

    assert!(erased.as_any_mut().downcast_mut::<String>().is_none());
}

#[test]
fn the_deletion_revokes_with_the_reason_of_a_user_initiated_end() {
    assert_eq!(REVOCATION_REASON, RevocationReason::UserInitiated);
}

#[test]
fn the_failures_of_a_removal_are_classified() {
    let cleanup = AccountRemovalError::Cleanup("boom".into());

    assert_eq!(AccountRemovalError::Gone.class(), ErrorClass::NotFound);
    assert_eq!(
        AccountRemovalError::Unavailable.class(),
        ErrorClass::Transient
    );
    assert_eq!(cleanup.class(), ErrorClass::Transient);
    assert_eq!(cleanup.to_string(), "a deletion cleanup failed");
    assert_eq!(
        std::error::Error::source(&cleanup).unwrap().to_string(),
        "boom"
    );
}
