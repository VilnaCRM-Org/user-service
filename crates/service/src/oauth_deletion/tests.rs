use std::any::Any;

use test_support::users::record;

use super::*;

/// The transaction of an adapter that is not PostgreSQL.
struct ElsewhereTransaction;

impl DeletionTransaction for ElsewhereTransaction {
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[tokio::test]
async fn a_deletion_that_does_not_run_on_postgresql_fails() {
    let user = User::restore(record(
        "00000000-0000-4000-8000-000000000001",
        "ann@example.com",
    ));

    let failure = OAuthCredentialsCleanup
        .cleanup(&mut ElsewhereTransaction, &user)
        .await
        .unwrap_err();

    assert_eq!(
        failure.to_string(),
        "the deletion does not run on PostgreSQL"
    );
}
