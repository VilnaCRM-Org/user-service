-- The mail records of a deleted account are found by the id of the user, which only the outbox row of the
-- event that caused the mail carried (`outbox_messages.record_key`, with no index: an index there slows
-- every write of an event). `record_key` copies it onto the delivery when the intent is written, so that
-- the removal is one index lookup on this table instead of a scan of the outbox.
--
-- The column is NULL for a delivery whose outbox row was not yet written when the intent was queued; the
-- removal reaches such a row through `mail_deliveries_unkeyed_event_idx`, which holds only those rows.
ALTER TABLE mail_deliveries ADD COLUMN record_key TEXT;

UPDATE mail_deliveries AS delivery
SET record_key = event.record_key
FROM outbox_messages AS event
WHERE event.id = delivery.event_id AND event.event_type = delivery.event_type;

CREATE INDEX mail_deliveries_record_key_idx ON mail_deliveries (record_key) WHERE record_key IS NOT NULL;
CREATE INDEX mail_deliveries_unkeyed_event_idx ON mail_deliveries (event_id, event_type) WHERE record_key IS NULL;
