-- no-transaction
-- Finds the deliveries that carry no key by the event that caused them; it holds only those rows.
-- The marker on the first line makes sqlx run the file outside a transaction, which CREATE INDEX CONCURRENTLY needs
-- (it takes SHARE UPDATE EXCLUSIVE and blocks neither reads nor writes of `mail_deliveries`). One statement per file:
-- sqlx sends a no-transaction file as one simple query, and several statements would make it an implicit transaction.
-- A build that fails leaves an INVALID index, which IF NOT EXISTS would then skip: drop it before a retry.
CREATE INDEX CONCURRENTLY IF NOT EXISTS mail_deliveries_unkeyed_event_idx ON mail_deliveries (event_id, event_type) WHERE record_key IS NULL;
