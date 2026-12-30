//! The applied migrations that this release does not know. After a rollback the database is ahead
//! of the older release: its schema is expand-only, so the older release runs on it and its
//! `migrate` has nothing to do. Any other unknown version is a gap in the history and an error.

use std::borrow::Cow;

use sqlx::migrate::{AppliedMigration, MigrateError, Migrator};

/// The versions of `applied` that are newer than every migration of `migrator`, in their order.
///
/// # Errors
///
/// Returns [`MigrateError::VersionMissing`] for an unknown version that is not newer than the
/// newest migration of `migrator`, and for every version when `migrator` has no migration.
pub(super) fn newer(
    applied: &[AppliedMigration],
    migrator: &Migrator,
) -> Result<Vec<i64>, MigrateError> {
    let newest = migrator.iter().map(|migration| migration.version).max();
    let mut newer = Vec::new();
    for version in applied.iter().map(|done| done.version) {
        if newest.is_some_and(|newest| version > newest) {
            newer.push(version);
        } else if !migrator.version_exists(version) {
            return Err(MigrateError::VersionMissing(version));
        }
    }
    Ok(newer)
}

/// `migrator` without the check of sqlx for unknown versions, which refuses the newer ones too.
/// Only for a database whose versions passed [`newer`]; the checksums are still compared.
pub(super) fn accepting_unknown(migrator: &Migrator) -> Migrator {
    Migrator {
        migrations: Cow::clone(&migrator.migrations),
        ignore_missing: true,
        locking: migrator.locking,
        no_tx: migrator.no_tx,
        table_name: Cow::clone(&migrator.table_name),
        create_schemas: Cow::clone(&migrator.create_schemas),
    }
}

/// The line that names the `newer` versions, or `None` when there is none.
pub(super) fn notice(newer: &[i64]) -> Option<String> {
    let versions: Vec<String> = newer.iter().map(ToString::to_string).collect();
    (!versions.is_empty()).then(|| {
        format!(
            "the database is ahead of this release, newer migrations stay applied: {}",
            versions.join(", ")
        )
    })
}

#[cfg(test)]
mod tests;
