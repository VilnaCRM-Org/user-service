use std::any::Any;

use test_support::users::record;

use super::*;

/// The transaction of an adapter that is not PostgreSQL.
struct ElsewhereTransaction;

impl ResetTransaction for ElsewhereTransaction {
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[tokio::test]
async fn a_reset_that_does_not_run_on_postgresql_fails() {
    let user = User::restore(record(
        "00000000-0000-4000-8000-000000000001",
        "ann@example.com",
    ));
    let hook = SocialIdentitiesReset::new(
        "events".to_owned(),
        Arc::new(test_support::clock::FakeClock::at(
            std::time::SystemTime::UNIX_EPOCH,
        )),
        Arc::new(test_support::id::SequenceUuidGenerator::starting_at(1)),
    );

    let failure = hook
        .reset(&mut ElsewhereTransaction, &user)
        .await
        .unwrap_err();

    assert_eq!(
        failure.to_string(),
        "the password reset does not run on PostgreSQL"
    );
}
