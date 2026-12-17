-- The durable intent of every mail: written in the transaction of the token it carries and delivered by
-- `service mail-relay` under a lease. `(event_id, event_type, subscriber, role)` is the delivery identity, so an
-- intent written twice stays one row. The payload (recipient, texts, raw token) is AES-256-GCM encrypted with a
-- key-id prefix; only the SHA-256 hash of the token is in the clear, for the currency check. `fence` grows with
-- every claim: only the holder of the latest value may record an outcome.
CREATE TABLE mail_deliveries (
    id UUID NOT NULL,
    event_id UUID NOT NULL,
    event_type TEXT NOT NULL,
    subscriber TEXT NOT NULL,
    role TEXT NOT NULL,
    message_id TEXT NOT NULL,
    token_kind TEXT,
    token_hash CHAR(64),
    payload TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending',
    attempts INTEGER NOT NULL DEFAULT 0,
    rcpt_failures INTEGER NOT NULL DEFAULT 0,
    fence BIGINT NOT NULL DEFAULT 0,
    lease_until TIMESTAMPTZ,
    next_attempt_at TIMESTAMPTZ NOT NULL,
    failure_reason TEXT,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL,
    settled_at TIMESTAMPTZ,
    CONSTRAINT mail_deliveries_pkey PRIMARY KEY (id),
    CONSTRAINT mail_deliveries_delivery_key UNIQUE (event_id, event_type, subscriber, role),
    CONSTRAINT mail_deliveries_status_check CHECK (status IN ('pending', 'sent', 'skipped', 'failed')),
    CONSTRAINT mail_deliveries_failure_reason_check CHECK (
        failure_reason IS NULL OR failure_reason IN (
            'permanent_rejection', 'message_rejected', 'max_attempts', 'lease_expired', 'rcpt_breaker_exhausted'
        )
    ),
    CONSTRAINT mail_deliveries_token_check CHECK ((token_kind IS NULL) = (token_hash IS NULL))
);

CREATE INDEX mail_deliveries_due_idx ON mail_deliveries (next_attempt_at, created_at) WHERE status = 'pending';
CREATE INDEX mail_deliveries_settled_at_idx ON mail_deliveries (settled_at) WHERE settled_at IS NOT NULL;
