use std::borrow::Cow;

use rstest::rstest;
use sqlx::SqlSafeStr as _;
use sqlx::migrate::{AppliedMigration, MigrateError, Migration, MigrationType, Migrator};

use super::{newer, notice};

fn migrator(versions: &[i64]) -> Migrator {
    let migrations = versions.iter().map(|version| {
        Migration::new(
            *version,
            Cow::Borrowed("known"),
            MigrationType::ReversibleUp,
            "SELECT 1".into_sql_str(),
            false,
        )
    });
    Migrator::with_migrations(migrations.collect())
}

fn applied(versions: &[i64]) -> Vec<AppliedMigration> {
    versions
        .iter()
        .map(|version| AppliedMigration {
            version: *version,
            checksum: Cow::Borrowed(&[]),
        })
        .collect()
}

#[rstest]
#[case::nothing_applied(&[10, 20], &[], &[])]
#[case::up_to_date(&[10, 20], &[10, 20], &[])]
#[case::ahead(&[10, 20], &[10, 20, 21, 30], &[21, 30])]
#[case::ahead_with_one_pending(&[10, 20], &[10, 21], &[21])]
fn only_the_versions_above_the_newest_known_one_are_newer(
    #[case] known: &[i64],
    #[case] done: &[i64],
    #[case] expected: &[i64],
) {
    assert_eq!(newer(&applied(done), &migrator(known)).unwrap(), expected);
}

#[rstest]
#[case::a_gap(&[10, 20], &[10, 15, 20], 15)]
#[case::older_than_all(&[10, 20], &[5, 30], 5)]
#[case::no_migration_is_known(&[], &[10], 10)]
fn every_other_unknown_version_is_refused(
    #[case] known: &[i64],
    #[case] done: &[i64],
    #[case] missing: i64,
) {
    let error = newer(&applied(done), &migrator(known)).unwrap_err();

    assert!(matches!(error, MigrateError::VersionMissing(version) if version == missing));
}

#[test]
fn the_notice_names_the_versions_only_when_there_are_some() {
    assert_eq!(notice(&[]), None);
    assert_eq!(
        notice(&[21, 30]).unwrap(),
        "the database is ahead of this release, newer migrations stay applied: 21, 30"
    );
}
