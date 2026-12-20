-- no-transaction
-- Copies `outbox_messages.record_key` onto the deliveries that already exist (the column was added by
-- `20271221010000`; a delivery queued after it carries its own key). A delivery whose outbox row is gone, or was not
-- yet written, keeps NULL on purpose (see `mail_deliveries_unkeyed_event_idx`).
--
-- One UPDATE of the whole table would hold its row locks, and make the table twice its size in dead tuples, in a
-- single transaction (about 24 s for 800,000 deliveries). The loop below walks the table by id in batches of 5,000
-- and commits after each one, so a writer waits for one batch at most (a few tens of milliseconds) and the dead
-- tuples are reclaimed by autovacuum as the loop goes. The marker on the first line makes sqlx run the file outside
-- a transaction, which COMMIT inside DO needs; sqlx sends the file as one simple query, so it holds this one
-- statement only. The batches are idempotent (`record_key IS NULL`) and each one is committed: a run that stops halfway
-- (a restart, or the statement timeout, which covers the whole DO statement and cannot be lifted from inside it) keeps
-- its progress and is repeated safely. On a large table raise `DATABASE_STATEMENT_TIMEOUT` of the migrate step first
-- (docs/operations.md, "Migrations and rollback"); at 800,000 deliveries the loop took 22 s.
DO $backfill$
DECLARE
    last_id UUID := '00000000-0000-0000-0000-000000000000';
    batch_end UUID;
BEGIN
    LOOP
        SELECT batch.id INTO batch_end
        FROM (SELECT id FROM mail_deliveries WHERE id > last_id ORDER BY id LIMIT 5000) AS batch
        ORDER BY batch.id DESC LIMIT 1;
        EXIT WHEN batch_end IS NULL;
        UPDATE mail_deliveries AS delivery
        SET record_key = event.record_key
        FROM outbox_messages AS event
        WHERE delivery.id > last_id AND delivery.id <= batch_end AND delivery.record_key IS NULL
          AND event.id = delivery.event_id AND event.event_type = delivery.event_type;
        last_id := batch_end;
        COMMIT;
    END LOOP;
END
$backfill$;
