//! The OAuth reaper against PostgreSQL: the semantics of the bundle command in bounded batches.

use oauth_infrastructure::persistence::reaper::PgOAuthReaper;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use time::OffsetDateTime;

fn before() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
}

fn at(offset_hours: i64) -> OffsetDateTime {
    before()
        .checked_add(time::Duration::hours(offset_hours))
        .unwrap()
}

async fn access(pool: &PgPool, id: &str, expiry: OffsetDateTime) {
    sqlx::query(
        "INSERT INTO oauth2_access_tokens (identifier, expiry, client) VALUES ($1, $2, 'c')",
    )
    .bind(id)
    .bind(expiry)
    .execute(pool)
    .await
    .unwrap();
}

async fn refresh(pool: &PgPool, id: &str, expiry: OffsetDateTime, access_token: Option<&str>) {
    sqlx::query(
        "INSERT INTO oauth2_refresh_tokens (identifier, expiry, access_token) VALUES ($1, $2, $3)",
    )
    .bind(id)
    .bind(expiry)
    .bind(access_token)
    .execute(pool)
    .await
    .unwrap();
}

async fn code(pool: &PgPool, id: &str, expiry: OffsetDateTime) {
    sqlx::query(
        "INSERT INTO oauth2_authorization_codes (identifier, expiry, client) VALUES ($1, $2, 'c')",
    )
    .bind(id)
    .bind(expiry)
    .execute(pool)
    .await
    .unwrap();
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn cleared(pool: &PgPool, batch: u32) -> Vec<(&'static str, u64)> {
    PgOAuthReaper::new(pool.clone(), batch)
        .reap(before())
        .await
        .into_iter()
        .map(|(table, outcome)| (table, outcome.unwrap()))
        .collect()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn expired_tokens_and_codes_go_and_live_ones_stay(pool: PgPool) {
    access(&pool, "a-old", at(-1)).await;
    access(&pool, "a-live", at(1)).await;
    refresh(&pool, "r-old", at(-1), None).await;
    refresh(&pool, "r-live", at(1), None).await;
    code(&pool, "c-old", at(-1)).await;
    code(&pool, "c-live", at(1)).await;

    let counts = cleared(&pool, 100).await;

    assert_eq!(
        counts,
        [
            ("oauth2_access_tokens", 1),
            ("oauth2_refresh_tokens", 1),
            ("oauth2_authorization_codes", 1)
        ]
    );
    assert_eq!(count(&pool, "oauth2_access_tokens").await, 1);
    assert_eq!(count(&pool, "oauth2_refresh_tokens").await, 1);
    assert_eq!(count(&pool, "oauth2_authorization_codes").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_live_refresh_token_of_an_expired_access_token_stays_with_a_null_reference(pool: PgPool) {
    access(&pool, "a-old", at(-1)).await;
    refresh(&pool, "r-live", at(1), Some("a-old")).await;

    cleared(&pool, 100).await;

    let reference: Option<String> = sqlx::query_scalar(
        "SELECT access_token FROM oauth2_refresh_tokens WHERE identifier = 'r-live'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(reference, None);
    assert_eq!(count(&pool, "oauth2_access_tokens").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_that_expires_exactly_now_is_not_expired_yet(pool: PgPool) {
    access(&pool, "a-edge", before()).await;

    let counts = cleared(&pool, 100).await;

    assert_eq!(counts[0], ("oauth2_access_tokens", 0));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_table_is_cleared_in_several_batches(pool: PgPool) {
    for index in 0..7 {
        access(&pool, &format!("a{index}"), at(-1)).await;
    }

    let counts = cleared(&pool, 3).await;

    assert_eq!(counts[0], ("oauth2_access_tokens", 7));
    assert_eq!(count(&pool, "oauth2_access_tokens").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn before_limits_the_run(pool: PgPool) {
    access(&pool, "a-old", at(-48)).await;
    access(&pool, "a-newer", at(-1)).await;

    let counts = PgOAuthReaper::new(pool.clone(), 100).reap(at(-24)).await;

    assert!(matches!(counts[0], ("oauth2_access_tokens", Ok(1))));
    assert_eq!(count(&pool, "oauth2_access_tokens").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_batch_of_zero_ends_after_one_run_and_deletes_nothing(pool: PgPool) {
    access(&pool, "a-old", at(-1)).await;

    let counts = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        PgOAuthReaper::new(pool.clone(), 0).reap(before()),
    )
    .await
    .expect("a batch of zero must not spin");

    assert!(matches!(counts[0], ("oauth2_access_tokens", Ok(0))));
    assert_eq!(count(&pool, "oauth2_access_tokens").await, 1);
}
