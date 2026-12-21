//! The batch loop of the reapers: one `DELETE` statement run again and again until a table has
//! nothing left to delete for it.

use sqlx::PgPool;
use time::OffsetDateTime;

/// Runs `statement` until it stops deleting and returns how many rows went in all.
///
/// The statement takes the cut-off instant as `$1` and the batch size as `$2`. The loop ends when
/// a run deletes fewer rows than `batch` and also when it deletes none, so a `batch` of 0, which
/// `LIMIT 0` turns into a statement that never deletes, ends after one run instead of spinning.
///
/// # Errors
///
/// Returns the error of the first statement that fails; the rows of the earlier batches stay
/// deleted.
pub async fn sweep(
    pool: &PgPool,
    statement: &'static str,
    cutoff: OffsetDateTime,
    batch: u32,
) -> Result<u64, sqlx::Error> {
    let mut total = 0_u64;
    loop {
        let deleted = sqlx::query(statement)
            .bind(cutoff)
            .bind(i64::from(batch))
            .execute(pool)
            .await?
            .rows_affected();
        total = total.saturating_add(deleted);
        if deleted == 0 || deleted < u64::from(batch) {
            return Ok(total);
        }
    }
}
