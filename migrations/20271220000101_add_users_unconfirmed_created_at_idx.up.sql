-- no-transaction
-- The partial index serves the reaper of unconfirmed accounts alone: it holds only the unconfirmed accounts.
-- The marker on the first line makes sqlx run the file outside a transaction, which CREATE INDEX CONCURRENTLY
-- needs (it takes SHARE UPDATE EXCLUSIVE and blocks neither reads nor writes). One statement per file: sqlx sends a
-- no-transaction file as one simple query, and several statements would make it an implicit transaction.
-- A build that fails leaves an INVALID index, which IF NOT EXISTS would then skip: drop it before a retry.
CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_users_unconfirmed_created_at ON users (created_at, id) WHERE confirmed = FALSE;
