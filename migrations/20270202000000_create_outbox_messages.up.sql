-- The transactional outbox: one row per event, written in the transaction of the change that raised it
-- and published to the broker by `service outbox-relay`. `position` orders the rows; `(id, event_type)`
-- is the delivery identity, so a row written twice stays one row.
CREATE TABLE outbox_messages (
    position BIGINT GENERATED ALWAYS AS IDENTITY,
    id UUID NOT NULL,
    topic TEXT NOT NULL,
    record_key TEXT NOT NULL,
    event_type TEXT NOT NULL,
    payload TEXT NOT NULL,
    occurred_at TIMESTAMPTZ NOT NULL,
    published_at TIMESTAMPTZ,
    CONSTRAINT outbox_messages_pkey PRIMARY KEY (position),
    CONSTRAINT outbox_messages_delivery_key UNIQUE (id, event_type)
);

CREATE INDEX outbox_messages_pending_idx ON outbox_messages (position) WHERE published_at IS NULL;
CREATE INDEX outbox_messages_occurred_at_idx ON outbox_messages (occurred_at);
CREATE INDEX outbox_messages_published_at_idx ON outbox_messages (published_at) WHERE published_at IS NOT NULL;
