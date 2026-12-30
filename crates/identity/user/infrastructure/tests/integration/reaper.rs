//! The reaper against PostgreSQL: expired rows go in bounded batches, live rows stay.

use std::time::Duration;

use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use time::OffsetDateTime;
use user_infrastructure::persistence::reaper::{PgReaper, Retention, rules};

const RETENTION: Retention = Retention {
    outbox_published: Duration::from_hours(24 * 14),
};

/// The instant the reaper is run for.
fn before() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
}

fn ago(span: Duration) -> OffsetDateTime {
    before()
        .checked_sub(time::Duration::try_from(span).unwrap())
        .unwrap()
}

fn ahead(span: Duration) -> OffsetDateTime {
    before()
        .checked_add(time::Duration::try_from(span).unwrap())
        .unwrap()
}

fn days(count: u64) -> Duration {
    Duration::from_hours(count.saturating_mul(24))
}

/// An INSERT per table; `$1` is a unique text key and `$2` the instant that the rule reads.
fn insert_sql(table: &str) -> &'static str {
    match table {
        "auth_sessions" => {
            "INSERT INTO auth_sessions (id, user_id, ip_address, user_agent, created_at, expires_at) \
             VALUES ($1, 'u', '127.0.0.1', 'agent', $2, $2)"
        }
        "auth_refresh_tokens" => {
            "INSERT INTO auth_refresh_tokens (id, session_id, user_id, token_hash, expires_at) \
             VALUES ($1, 's', 'u', lpad($1, 64, '0'), $2)"
        }
        "pending_two_factor" => {
            "INSERT INTO pending_two_factor (id, user_id, created_at, expires_at) VALUES ($1, 'u', $2, $2)"
        }
        "password_reset_tokens" => {
            "INSERT INTO password_reset_tokens (token_hash, user_id, expires_at, created_at) \
             VALUES (lpad($1, 64, '0'), $1, $2, $2)"
        }
        "email_change_requests" => {
            "INSERT INTO email_change_requests (confirmation_token_hash, cancellation_token_hash, user_id, \
             old_email, new_email, expires_at, created_at, request_seq) \
             VALUES (lpad($1, 64, 'c'), lpad($1, 64, 'x'), $1, 'a@example.com', 'b@example.com', $2, $2, 1)"
        }
        "confirmation_tokens" => {
            "INSERT INTO confirmation_tokens (token_hash, user_id, email, times_sent, allowed_to_send_after, \
             expires_at) VALUES (lpad($1, 64, '0'), $1, 'a@example.com', 1, $2, $2)"
        }
        "passkey_challenges" => {
            "INSERT INTO passkey_challenges (id, purpose, challenge, options, state, created_at, expires_at) \
             VALUES ($1, 'authentication', 'c', 'o', 's', $2, $2)"
        }
        "recovery_codes" => {
            "INSERT INTO recovery_codes (id, user_id, code_hash, used_at) VALUES ($1, 'u', 'h', $2)"
        }
        "mail_deliveries" => {
            "INSERT INTO mail_deliveries (id, event_id, event_type, subscriber, role, message_id, payload, \
             status, next_attempt_at, created_at, updated_at, settled_at) \
             VALUES (gen_random_uuid(), gen_random_uuid(), 'e', $1, 'r', $1, 'p', 'sent', $2, $2, $2, $2)"
        }
        "outbox_messages" => {
            "INSERT INTO outbox_messages (id, topic, record_key, event_type, payload, occurred_at, published_at) \
             VALUES (gen_random_uuid(), 't', $1, 'e', 'p', $2, $2)"
        }
        "processed_messages" => {
            "INSERT INTO processed_messages (event_id, event_type, status, lease_expires_at, expires_at) \
             VALUES (gen_random_uuid(), $1, 'done', $2, $2)"
        }
        "fallback_buckets" => {
            "INSERT INTO fallback_buckets (key, tokens, counted_at, accepted, expires_at) \
             VALUES (sha256(convert_to($1, 'UTF8')), 1, 0, TRUE, $2)"
        }
        "fallback_entries" => {
            "INSERT INTO fallback_entries (key, value, expires_at) \
             VALUES (sha256(convert_to($1, 'UTF8')), '1', $2)"
        }
        "signup_mail_recipients" => {
            "INSERT INTO signup_mail_recipients (digest, ordered, expires_at) VALUES ($1::bytea, 1, $2)"
        }
        other => panic!("no fixture for {other}"),
    }
}

async fn insert(pool: &PgPool, table: &str, key: &str, instant: OffsetDateTime) {
    sqlx::query(insert_sql(table))
        .bind(key)
        .bind(instant)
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

fn reaper(pool: &PgPool, batch: u32) -> PgReaper {
    PgReaper::new(pool.clone(), RETENTION, batch)
}

async fn reaped(reaper: &PgReaper, table: &str, at: OffsetDateTime) -> u64 {
    reaper
        .reap(at)
        .await
        .into_iter()
        .find(|(name, _)| *name == table)
        .unwrap_or_else(|| panic!("{table} is not reaped"))
        .1
        .unwrap()
}

/// One test per table: the expired row goes, the live one stays.
macro_rules! expired_rows_go_and_live_rows_stay {
    ($($name:ident: $table:literal,)+) => {$(
        #[sqlx::test(migrator = "MIGRATOR")]
        async fn $name(pool: PgPool) {
            insert(&pool, $table, "expired", ago(days(60))).await;
            insert(&pool, $table, "live", ahead(days(1))).await;

            let deleted = reaped(&reaper(&pool, 100), $table, before()).await;

            assert_eq!(deleted, 1);
            assert_eq!(count(&pool, $table).await, 1);
        }
    )+};
}

expired_rows_go_and_live_rows_stay! {
    expired_sessions_go: "auth_sessions",
    expired_refresh_tokens_go: "auth_refresh_tokens",
    expired_pending_two_factor_steps_go: "pending_two_factor",
    expired_password_reset_tokens_go: "password_reset_tokens",
    expired_email_change_requests_go: "email_change_requests",
    expired_confirmation_tokens_go: "confirmation_tokens",
    expired_passkey_challenges_go: "passkey_challenges",
    used_recovery_codes_past_retention_go: "recovery_codes",
    settled_mail_past_retention_goes: "mail_deliveries",
    published_outbox_rows_past_retention_go: "outbox_messages",
    expired_processed_messages_go: "processed_messages",
    expired_buckets_of_the_standby_go: "fallback_buckets",
    expired_entries_of_the_standby_go: "fallback_entries",
    recipient_counts_of_past_days_go: "signup_mail_recipients",
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn every_rule_of_the_reaper_has_a_fixture_and_a_table(pool: PgPool) {
    for rule in rules(RETENTION) {
        insert(&pool, rule.table, "k", ago(days(60))).await;
    }

    let outcomes = reaper(&pool, 100).reap(before()).await;

    assert_eq!(outcomes.len(), rules(RETENTION).len());
    assert!(outcomes.iter().all(|(_, outcome)| matches!(outcome, Ok(1))));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_step_keeps_an_hour_of_grace_after_it_expires(pool: PgPool) {
    for table in ["pending_two_factor", "passkey_challenges"] {
        insert(&pool, table, "recent", ago(Duration::from_mins(10))).await;
        insert(&pool, table, "old", ago(Duration::from_hours(2))).await;

        let deleted = reaped(&reaper(&pool, 100), table, before()).await;

        assert_eq!(deleted, 1, "{table}");
        assert_eq!(count(&pool, table).await, 1, "{table}");
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_settled_mail_and_a_spent_code_are_kept_for_thirty_days(pool: PgPool) {
    for table in ["mail_deliveries", "recovery_codes"] {
        insert(&pool, table, "kept", ago(days(29))).await;
        insert(&pool, table, "gone", ago(days(31))).await;

        let deleted = reaped(&reaper(&pool, 100), table, before()).await;

        assert_eq!(deleted, 1, "{table}");
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_pending_mail_and_an_unused_code_are_never_reaped(pool: PgPool) {
    sqlx::query(
        "INSERT INTO mail_deliveries (id, event_id, event_type, subscriber, role, message_id, payload, \
         next_attempt_at, created_at, updated_at) \
         VALUES (gen_random_uuid(), gen_random_uuid(), 'e', 's', 'r', 'm', 'p', now(), now(), now())",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO recovery_codes (id, user_id, code_hash) VALUES ('c', 'u', 'h')")
        .execute(&pool)
        .await
        .unwrap();

    let outcomes = reaper(&pool, 100).reap(ahead(days(3_650))).await;

    assert!(outcomes.iter().all(|(_, outcome)| matches!(outcome, Ok(0))));
    assert_eq!(count(&pool, "mail_deliveries").await, 1);
    assert_eq!(count(&pool, "recovery_codes").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn failed_and_skipped_mail_follow_the_same_retention_as_sent_mail(pool: PgPool) {
    for (key, status, reason) in [
        ("f", "failed", Some("max_attempts")),
        ("s", "skipped", None),
        ("k", "sent", None),
    ] {
        sqlx::query(
            "INSERT INTO mail_deliveries (id, event_id, event_type, subscriber, role, message_id, payload, \
             status, failure_reason, next_attempt_at, created_at, updated_at, settled_at) \
             VALUES (gen_random_uuid(), gen_random_uuid(), 'e', $1, 'r', $1, 'p', $2, $3, $4, $4, $4, $4)",
        )
        .bind(key)
        .bind(status)
        .bind(reason)
        .bind(ago(days(40)))
        .execute(&pool)
        .await
        .unwrap();
    }

    let deleted = reaped(&reaper(&pool, 100), "mail_deliveries", before()).await;

    assert_eq!(deleted, 3);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_unpublished_outbox_row_is_never_reaped_and_a_published_one_waits_fourteen_days(
    pool: PgPool,
) {
    sqlx::query(
        "INSERT INTO outbox_messages (id, topic, record_key, event_type, payload, occurred_at) \
         VALUES (gen_random_uuid(), 't', 'unpublished', 'e', 'p', $1)",
    )
    .bind(ago(days(400)))
    .execute(&pool)
    .await
    .unwrap();
    insert(&pool, "outbox_messages", "recent", ago(days(13))).await;
    insert(&pool, "outbox_messages", "old", ago(days(15))).await;

    let deleted = reaped(&reaper(&pool, 100), "outbox_messages", before()).await;

    assert_eq!(deleted, 1);
    assert_eq!(count(&pool, "outbox_messages").await, 2);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn before_limits_the_run_to_the_rows_that_ended_before_it(pool: PgPool) {
    insert(&pool, "auth_sessions", "old", ago(days(10))).await;
    insert(&pool, "auth_sessions", "newer", ago(days(2))).await;

    let deleted = reaped(&reaper(&pool, 100), "auth_sessions", ago(days(5))).await;

    assert_eq!(deleted, 1);
    assert_eq!(count(&pool, "auth_sessions").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_table_is_cleared_in_several_batches_and_the_count_is_the_total(pool: PgPool) {
    for index in 0..7 {
        insert(&pool, "auth_sessions", &format!("s{index}"), ago(days(60))).await;
    }
    insert(&pool, "auth_sessions", "live", ahead(days(1))).await;

    let deleted = reaped(&reaper(&pool, 3), "auth_sessions", before()).await;

    assert_eq!(deleted, 7);
    assert_eq!(count(&pool, "auth_sessions").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_batch_that_ends_exactly_at_its_size_needs_one_more_statement_and_still_ends(
    pool: PgPool,
) {
    for index in 0..6 {
        insert(&pool, "auth_sessions", &format!("s{index}"), ago(days(60))).await;
    }

    let deleted = reaped(&reaper(&pool, 3), "auth_sessions", before()).await;

    assert_eq!(deleted, 6);
    assert_eq!(count(&pool, "auth_sessions").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_second_run_finds_nothing(pool: PgPool) {
    insert(&pool, "auth_sessions", "old", ago(days(60))).await;
    let reaper = reaper(&pool, 100);
    reaper.reap(before()).await;

    let outcomes = reaper.reap(before()).await;

    assert!(outcomes.iter().all(|(_, outcome)| matches!(outcome, Ok(0))));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_row_that_another_transaction_holds_is_skipped_not_waited_for(pool: PgPool) {
    insert(&pool, "auth_sessions", "held", ago(days(60))).await;
    insert(&pool, "auth_sessions", "free", ago(days(60))).await;
    let mut holder = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM auth_sessions WHERE id = 'held' FOR UPDATE")
        .execute(&mut *holder)
        .await
        .unwrap();

    let deleted = reaped(&reaper(&pool, 100), "auth_sessions", before()).await;
    holder.rollback().await.unwrap();

    assert_eq!(deleted, 1);
    assert_eq!(count(&pool, "auth_sessions").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn every_expiry_column_has_an_index(pool: PgPool) {
    for (table, column) in [
        ("auth_sessions", "expires_at"),
        ("auth_refresh_tokens", "expires_at"),
        ("pending_two_factor", "expires_at"),
        ("password_reset_tokens", "expires_at"),
        ("email_change_requests", "expires_at"),
        ("confirmation_tokens", "expires_at"),
        ("passkey_challenges", "expires_at"),
        ("recovery_codes", "used_at"),
        ("mail_deliveries", "settled_at"),
        ("outbox_messages", "published_at"),
        ("processed_messages", "expires_at"),
        ("oauth2_access_tokens", "expiry"),
        ("oauth2_refresh_tokens", "expiry"),
        ("oauth2_authorization_codes", "expiry"),
    ] {
        let indexed: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_indexes WHERE tablename = $1 \
             AND indexdef LIKE '%(' || $2 || ')%')",
        )
        .bind(table)
        .bind(column)
        .fetch_one(&pool)
        .await
        .unwrap();

        assert!(indexed, "{table}.{column} has no index");
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_batch_of_zero_ends_after_one_run_and_deletes_nothing(pool: PgPool) {
    insert(&pool, "auth_sessions", "old", ago(days(1))).await;

    let outcomes = tokio::time::timeout(Duration::from_secs(10), reaper(&pool, 0).reap(before()))
        .await
        .expect("a batch of zero must not spin");

    assert!(
        outcomes
            .iter()
            .all(|(_table, outcome)| matches!(outcome, Ok(0)))
    );
    assert_eq!(count(&pool, "auth_sessions").await, 1);
}
