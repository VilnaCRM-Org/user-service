use std::time::Duration;

use sqlx::postgres::PgPoolOptions;

use super::UnitOfWork;

#[tokio::test]
async fn beginning_on_an_unreachable_database_fails_within_the_acquire_timeout() {
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(200))
        .connect_lazy("postgres://app:unused@127.0.0.1:1/app")
        .unwrap();

    let started = UnitOfWork::begin(&pool).await;

    assert!(started.is_err());
}
