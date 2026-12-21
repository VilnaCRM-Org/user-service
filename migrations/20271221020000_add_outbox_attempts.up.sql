-- The number of times the broker refused a row. The relay skips a row that the broker refuses (it is released
-- with its claim cleared and the relay goes on with the other keys of the batch) and adds one here, so that a
-- poison row is visible (`SELECT position, attempts FROM outbox_messages WHERE attempts > 0`) while it never
-- blocks the rows of the other keys. A row is not dropped or parked: it is tried again on every round.
--
-- NOT NULL with a constant default is a catalogue change on PostgreSQL 11 and later: no rewrite, no long lock.
ALTER TABLE outbox_messages ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0;
