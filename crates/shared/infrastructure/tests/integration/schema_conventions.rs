//! The conventions of the schema of the migrated database: `snake_case` names, time zones on every
//! timestamp, a typed user id, an index that leads with `user_id` for every per-user table and no
//! foreign key but the one of the OAuth refresh tokens.

use shared_infrastructure::persistence::MIGRATOR;
use sqlx::{PgPool, Row as _};

#[sqlx::test(migrator = "MIGRATOR")]
async fn every_column_name_is_snake_case(pool: PgPool) {
    let offenders: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text || '.' || column_name::text FROM information_schema.columns \
         WHERE table_schema = current_schema() AND table_name <> '_sqlx_migrations' \
         AND column_name::text !~ '^[a-z][a-z0-9]*(_[a-z0-9]+)*$' ORDER BY 1",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(offenders, Vec::<String>::new());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn no_column_is_a_timestamp_without_a_time_zone(pool: PgPool) {
    let offenders: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text || '.' || column_name::text FROM information_schema.columns \
         WHERE table_schema = current_schema() AND data_type = 'timestamp without time zone' \
         ORDER BY 1",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(offenders, Vec::<String>::new());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_id_of_a_user_is_a_uuid(pool: PgPool) {
    let data_type: String = sqlx::query_scalar(
        "SELECT data_type::text FROM information_schema.columns \
         WHERE table_schema = current_schema() AND table_name = 'users' AND column_name = 'id'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(data_type, "uuid");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn every_per_user_table_has_an_index_that_leads_with_the_user_id(pool: PgPool) {
    let per_user: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT table_name) FROM information_schema.columns \
         WHERE table_schema = current_schema() AND column_name = 'user_id'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(per_user >= 10, "only {per_user} per-user tables were found");
    let unindexed: Vec<String> = sqlx::query_scalar(
        "SELECT c.table_name::text FROM information_schema.columns c \
         WHERE c.table_schema = current_schema() AND c.column_name = 'user_id' \
         AND NOT EXISTS ( \
             SELECT 1 FROM pg_index i \
             JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = i.indkey[0] \
             WHERE i.indrelid = (quote_ident(c.table_schema) || '.' || quote_ident(c.table_name))::regclass \
             AND a.attname = 'user_id') \
         ORDER BY 1",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(unindexed, Vec::<String>::new());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_only_foreign_key_is_the_refresh_to_access_token_one_that_sets_null(pool: PgPool) {
    let keys = sqlx::query(
        "SELECT conrelid::regclass::text AS child, confrelid::regclass::text AS parent, \
         confdeltype::text AS on_delete FROM pg_constraint \
         WHERE contype = 'f' AND connamespace = current_schema()::regnamespace",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].get::<String, _>("child"), "oauth2_refresh_tokens");
    assert_eq!(keys[0].get::<String, _>("parent"), "oauth2_access_tokens");
    // `n` is SET NULL.
    assert_eq!(keys[0].get::<String, _>("on_delete"), "n");
}
