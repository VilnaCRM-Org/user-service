//! The shape of the four tables: the one foreign key, the indexes and the secret check.

use shared_infrastructure::persistence::MIGRATOR;
use sqlx::{PgPool, Row as _};

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_only_foreign_key_links_a_refresh_token_to_its_access_token_and_clears_on_delete(
    pool: PgPool,
) {
    let keys = sqlx::query(
        "SELECT conrelid::regclass::text AS child, confrelid::regclass::text AS parent, \
         confdeltype::text AS on_delete \
         FROM pg_constraint WHERE contype = 'f' AND conrelid::regclass::text LIKE 'oauth2\\_%'",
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

#[sqlx::test(migrator = "MIGRATOR")]
async fn no_other_table_has_a_foreign_key_to_or_from_the_clients(pool: PgPool) {
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_constraint WHERE contype = 'f' \
         AND (conrelid::regclass::text = 'oauth2_clients' OR confrelid::regclass::text = 'oauth2_clients')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(count, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn deleting_an_access_token_sets_the_access_token_of_its_refresh_tokens_to_null(
    pool: PgPool,
) {
    sqlx::query(
        "INSERT INTO oauth2_access_tokens (identifier, expiry, client) VALUES ('a1', now(), 'c')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO oauth2_refresh_tokens (identifier, expiry, access_token) VALUES ('r1', now(), 'a1')",
    )
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query("DELETE FROM oauth2_access_tokens WHERE identifier = 'a1'")
        .execute(&pool)
        .await
        .unwrap();

    let link: Option<String> = sqlx::query_scalar(
        "SELECT access_token FROM oauth2_refresh_tokens WHERE identifier = 'r1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(link, None);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_expiry_and_lookup_columns_are_indexed(pool: PgPool) {
    let indexes: Vec<String> = sqlx::query_scalar(
        "SELECT indexname FROM pg_indexes WHERE tablename LIKE 'oauth2\\_%' AND indexname LIKE '%\\_idx' \
         ORDER BY indexname",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(
        indexes,
        [
            "oauth2_access_tokens_client_idx",
            "oauth2_access_tokens_expiry_idx",
            "oauth2_access_tokens_user_identifier_idx",
            "oauth2_authorization_codes_client_idx",
            "oauth2_authorization_codes_expiry_idx",
            "oauth2_authorization_codes_user_identifier_idx",
            "oauth2_clients_active_idx",
            "oauth2_refresh_tokens_access_token_idx",
            "oauth2_refresh_tokens_authorization_code_idx",
            "oauth2_refresh_tokens_client_idx",
            "oauth2_refresh_tokens_expiry_idx",
            "oauth2_refresh_tokens_user_identifier_idx",
        ]
    );
}
