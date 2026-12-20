ALTER TABLE outbox_messages
    DROP COLUMN claimed_until,
    DROP COLUMN claim_token;
