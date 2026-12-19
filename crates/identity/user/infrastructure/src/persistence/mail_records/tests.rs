use std::time::Duration;

use sqlx::postgres::PgPoolOptions;

use super::*;

#[tokio::test]
async fn a_failed_database_is_reported_as_the_store_error() {
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(200))
        .connect_lazy("postgres://user:pass@127.0.0.1:1/none")
        .unwrap();

    let outcome = PgMailRecords::new(pool)
        .remove_for_user(Uuid::from_uuid(uuid::Uuid::from_u128(1)))
        .await;

    assert_eq!(outcome, Err(MailRecordsError));
}
