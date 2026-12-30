use std::time::Duration;

use super::*;

/// 2027-01-10 12:00:00 UTC.
fn noon() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_799_582_400).unwrap()
}

const RETENTION: Retention = Retention {
    outbox_published: Duration::from_hours(24 * 14),
};

fn rule(table: &str) -> Rule {
    rules(RETENTION)
        .into_iter()
        .find(|rule| rule.table == table)
        .unwrap()
}

#[test]
fn every_rule_names_a_table_once_and_reads_the_cutoff() {
    let rules = rules(RETENTION);

    let mut tables: Vec<_> = rules.iter().map(|rule| rule.table).collect();
    tables.sort_unstable();
    tables.dedup();
    assert_eq!(tables.len(), rules.len());
    assert!(rules.iter().all(|rule| rule.statement.contains("< $1 ")));
    assert!(rules.iter().all(|rule| rule.statement.contains(rule.table)));
}

#[test]
fn the_windows_are_those_of_the_design() {
    assert_eq!(rule("auth_sessions").window, Duration::ZERO);
    assert_eq!(rule("pending_two_factor").window, Duration::from_hours(1));
    assert_eq!(rule("passkey_challenges").window, Duration::from_hours(1));
    assert_eq!(rule("mail_deliveries").window, Duration::from_hours(720));
    assert_eq!(rule("recovery_codes").window, Duration::from_hours(720));
    assert_eq!(rule("outbox_messages").window, Duration::from_hours(336));
    assert_eq!(rule("processed_messages").window, Duration::ZERO);
    assert_eq!(rule("fallback_buckets").window, Duration::ZERO);
    assert_eq!(rule("fallback_entries").window, Duration::ZERO);
}

#[test]
fn the_cutoff_is_the_instant_minus_the_window() {
    let before = noon();

    assert_eq!(
        cutoff(before, Duration::from_hours(1)),
        noon() - time::Duration::HOUR
    );
    assert_eq!(cutoff(before, Duration::ZERO), before);
}

#[test]
fn a_window_that_reaches_before_the_representable_range_stops_at_the_epoch() {
    assert_eq!(
        cutoff(
            time::PrimitiveDateTime::MIN.assume_utc(),
            Duration::from_hours(1)
        ),
        OffsetDateTime::UNIX_EPOCH
    );
    assert_eq!(cutoff(noon(), Duration::MAX), OffsetDateTime::UNIX_EPOCH);
}

#[test]
fn a_batch_deletes_the_rows_the_locking_select_picked() {
    assert_eq!(
        rule("auth_sessions").statement,
        "DELETE FROM auth_sessions WHERE ctid = ANY(ARRAY(SELECT ctid FROM auth_sessions \
         WHERE expires_at < $1 LIMIT $2 FOR UPDATE SKIP LOCKED))"
    );
}

#[tokio::test]
async fn an_unreachable_database_fails_every_table_and_the_others_still_run() {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(100))
        .connect_lazy("postgres://app:pw@127.0.0.1:1/app")
        .unwrap();
    let reaper = PgReaper::new(pool, RETENTION, 10);

    let outcomes = reaper.reap(noon()).await;

    assert_eq!(outcomes.len(), rules(RETENTION).len());
    assert!(outcomes.iter().all(|(_table, outcome)| outcome.is_err()));
}
