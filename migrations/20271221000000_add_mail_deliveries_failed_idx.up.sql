-- no-transaction
-- The backlog probe counts the failed mail (`SELECT count(*) FROM mail_deliveries WHERE status = 'failed'`),
-- which no index served: a parallel sequential scan of the whole table on every probe (66-88 ms at 800k rows).
-- The partial index holds only the failed rows, so the probe becomes an index-only scan (1.2 ms).
-- The marker on the first line makes sqlx run the file outside a transaction, which CREATE INDEX CONCURRENTLY
-- needs (it takes SHARE UPDATE EXCLUSIVE and blocks neither reads nor writes). One statement per file: sqlx
-- sends a no-transaction file as one simple query, and several statements would make it an implicit transaction.
-- A build that fails leaves an INVALID index, which IF NOT EXISTS would then skip: drop it before a retry.
CREATE INDEX CONCURRENTLY IF NOT EXISTS mail_deliveries_failed_idx ON mail_deliveries (id) WHERE status = 'failed';
