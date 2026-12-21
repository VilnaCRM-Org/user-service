use std::time::Duration;

use super::*;

#[test]
fn the_tables_are_cleared_in_the_order_of_the_bundle() {
    let names: Vec<_> = TABLES.iter().map(|table| table.name).collect();

    assert_eq!(
        names,
        [
            "oauth2_access_tokens",
            "oauth2_refresh_tokens",
            "oauth2_authorization_codes"
        ]
    );
}

#[test]
fn a_batch_deletes_the_rows_the_locking_select_picked() {
    assert_eq!(
        TABLES[0].statement,
        "DELETE FROM oauth2_access_tokens WHERE ctid = ANY(ARRAY(SELECT ctid FROM \
         oauth2_access_tokens WHERE expiry < $1 LIMIT $2 FOR UPDATE SKIP LOCKED))"
    );
}

#[tokio::test]
async fn an_unreachable_database_fails_every_table_and_the_others_still_run() {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(100))
        .connect_lazy("postgres://app:pw@127.0.0.1:1/app")
        .unwrap();

    let outcomes = PgOAuthReaper::new(pool, 10)
        .reap(OffsetDateTime::UNIX_EPOCH)
        .await;

    let tables: Vec<_> = outcomes.iter().map(|(table, _)| *table).collect();
    assert_eq!(tables, TABLES.map(|table| table.name));
    assert!(outcomes.iter().all(|(_table, outcome)| outcome.is_err()));
}
