-- no-transaction
-- Finds the mail records of a deleted account by the id of the user, among the deliveries that carry a key.
-- The marker on the first line makes sqlx run the file outside a transaction, which CREATE INDEX CONCURRENTLY needs
-- (it takes SHARE UPDATE EXCLUSIVE and blocks neither reads nor writes of `mail_deliveries`). One statement per file:
-- sqlx sends a no-transaction file as one simple query, and several statements would make it an implicit transaction.
-- A build that fails leaves an INVALID index, which IF NOT EXISTS would then skip: drop it before a retry.
CREATE INDEX CONCURRENTLY IF NOT EXISTS mail_deliveries_record_key_idx ON mail_deliveries (record_key) WHERE record_key IS NOT NULL;
