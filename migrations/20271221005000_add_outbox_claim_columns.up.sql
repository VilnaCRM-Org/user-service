-- The leased claim of the outbox relay. The relay no longer keeps a transaction open while it publishes: it claims a
-- batch with one short UPDATE that stamps `claim_token` (unique to the claim) and `claimed_until` (the end of the
-- lease), publishes with no transaction and no connection, and marks the rows published with a second short UPDATE
-- that matches only rows that still carry its token. A relay that stalled past its lease finds its token gone and
-- marks nothing; the row is published again by whoever claimed it (at least once, consumers deduplicate by event id).
--
-- Both columns are nullable without a default, so the change rewrites nothing; neither is indexed, so claiming a row
-- is a HOT update whenever the page has room. NULL means unclaimed; a claim whose `claimed_until` is in the past is
-- free again.
ALTER TABLE outbox_messages
    ADD COLUMN claim_token UUID,
    ADD COLUMN claimed_until TIMESTAMPTZ;
