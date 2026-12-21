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

/// The columns named `id` or `*_id` that are UUIDs. A table that is added with such a column is
/// listed here, or in [`TEXT_IDS`] with its reason, in the migration that adds it: the test fails
/// until it is.
const UUID_IDS: [&str; 5] = [
    "mail_deliveries.event_id",
    "mail_deliveries.id",
    "outbox_messages.id",
    "processed_messages.event_id",
    "users.id",
];

/// The columns named `id` or `*_id` that are text, with the reason of each group: the identifier
/// is opaque text that the service does not generate as a UUID (a random session, token or
/// challenge id, a WebAuthn credential id, the id of an account at a social provider, the
/// `Message-ID` of a mail), or it holds the text of `users.id` and is never joined by the database
/// (there is no foreign key between user tables).
const TEXT_IDS: [&str; 24] = [
    "auth_refresh_tokens.id",
    "auth_refresh_tokens.session_id",
    "auth_refresh_tokens.user_id",
    "auth_sessions.id",
    "auth_sessions.user_id",
    "confirmation_tokens.user_id",
    "email_change_requests.user_id",
    "mail_deliveries.message_id",
    "passkey_challenges.id",
    "passkey_challenges.user_id",
    "passkey_credentials.credential_id",
    "passkey_credentials.id",
    "passkey_credentials.user_id",
    "password_reset_tokens.user_id",
    "pending_two_factor.id",
    "pending_two_factor.user_id",
    "recovery_codes.id",
    "recovery_codes.user_id",
    "social_identities.id",
    "social_identities.provider_id",
    "social_identities.user_id",
    "social_identity_unlinks.id",
    "social_identity_unlinks.provider_id",
    "social_identity_unlinks.user_id",
];

async fn id_columns(pool: &PgPool) -> Vec<(String, String)> {
    let rows = sqlx::query(
        "SELECT table_name::text || '.' || column_name::text AS name, data_type::text AS data_type \
         FROM information_schema.columns \
         WHERE table_schema = current_schema() AND table_name <> '_sqlx_migrations' \
         AND (column_name = 'id' OR column_name LIKE '%\\_id')",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let mut columns: Vec<(String, String)> = rows
        .iter()
        .map(|row| (row.get("name"), row.get("data_type")))
        .collect();
    columns.sort();
    columns
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn every_id_column_is_a_uuid_or_a_listed_text_exception(pool: PgPool) {
    let columns = id_columns(&pool).await;

    let uuids: Vec<&str> = columns
        .iter()
        .filter(|(_, data_type)| data_type == "uuid")
        .map(|(name, _)| name.as_str())
        .collect();
    let others: Vec<&str> = columns
        .iter()
        .filter(|(_, data_type)| data_type != "uuid")
        .map(|(name, _)| name.as_str())
        .collect();

    assert_eq!(uuids, UUID_IDS);
    assert_eq!(others, TEXT_IDS);
}
