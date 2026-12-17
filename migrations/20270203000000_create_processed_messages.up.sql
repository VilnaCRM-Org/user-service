-- The log of the messages that a consumer applied: one row per `(event_id, event_type)`, so that a
-- second delivery has no second side effect. `processing` rows carry a lease that another worker
-- may take over once it ran out; `done` rows are remembered until `expires_at`.
CREATE TABLE processed_messages (
    event_id UUID NOT NULL,
    event_type TEXT NOT NULL,
    status TEXT NOT NULL,
    lease_expires_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT processed_messages_pkey PRIMARY KEY (event_id, event_type),
    CONSTRAINT processed_messages_status_check CHECK (status IN ('processing', 'done'))
);

CREATE INDEX processed_messages_expires_at_idx ON processed_messages (expires_at);
