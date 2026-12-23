//! The indexes of the service's schema that PostgreSQL does not use. A concurrent build that fails,
//! on a statement timeout for one, leaves such an index; a retried migration skips it by its name
//! (`IF NOT EXISTS`) and succeeds. `migrate` reports it and never changes it.

use sqlx::PgPool;

/// An invalid index, its name quoted as SQL needs it.
#[derive(sqlx::FromRow)]
pub(super) struct InvalidIndex {
    pub(super) name: String,
    /// The new or old copy that a failed `REINDEX CONCURRENTLY` leaves beside the index.
    pub(super) leftover: bool,
    /// Another session may still be building it. A build is matched by its table, because a
    /// `REINDEX CONCURRENTLY` does not name the invalid copy it builds, and one of a whole table
    /// may name its TOAST table. A role that may not see
    /// that session's progress cannot tell the table, so any such build in this database counts.
    pub(super) building: bool,
}

/// # Errors
///
/// Returns the error of the database.
pub(super) async fn invalid(pool: &PgPool) -> Result<Vec<InvalidIndex>, sqlx::Error> {
    sqlx::query_as(
        "SELECT format('%I.%I', n.nspname, c.relname) AS name, \
         c.relname ~ '_cc(new|old)[0-9]*$' AS leftover, \
         EXISTS (SELECT 1 FROM pg_stat_progress_create_index p \
                 WHERE p.datname = current_database() \
                   AND (p.relid IN (i.indrelid, (SELECT reltoastrelid FROM pg_class WHERE oid = i.indrelid)) OR p.relid IS NULL)) AS building \
         FROM pg_index i \
         JOIN pg_class c ON c.oid = i.indexrelid \
         JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE NOT i.indisvalid AND n.nspname = current_schema() \
         ORDER BY 1",
    )
    .fetch_all(pool)
    .await
}

pub(super) fn in_progress_message(index: &InvalidIndex) -> String {
    let name = &index.name;
    format!(
        "index {name} is still being built by another session: run migrate again once it has finished"
    )
}

/// What says how to repair every broken index of `indexes`, or `None` when none is broken.
pub(super) fn repair_message(indexes: &[InvalidIndex]) -> Option<String> {
    let broken: Vec<String> = indexes
        .iter()
        .filter(|index| !index.building)
        .map(|index| {
            let name = &index.name;
            let verb = if index.leftover { "DROP" } else { "REINDEX" };
            format!(
                "invalid index {name}, PostgreSQL does not use it: repair it over the migration \
                 connection with `{verb} INDEX CONCURRENTLY {name};`"
            )
        })
        .collect();
    (!broken.is_empty()).then(|| broken.join("; "))
}

#[cfg(test)]
mod tests;
