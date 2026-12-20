DROP INDEX IF EXISTS mail_deliveries_unkeyed_event_idx;
DROP INDEX IF EXISTS mail_deliveries_record_key_idx;
ALTER TABLE mail_deliveries DROP COLUMN IF EXISTS record_key;
