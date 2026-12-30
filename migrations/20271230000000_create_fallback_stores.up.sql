-- What the rate limiters, the lockouts and the social sign-in keep while Valkey does not answer (ADR 0014). Both tables
-- are UNLOGGED: a write waits neither for the disk nor for a standby server, and a crash or a failover empties them. A key
-- is a SHA-256, never an address, an e-mail or a state. `service reap` deletes the rows past expires_at.
--
-- No index holds a column that an update changes, so the updates of a busy bucket can stay on its page (HOT) and are
-- pruned there. The tables carry no storage options: a fill factor of 50 gained less than 10%.
CREATE UNLOGGED TABLE fallback_buckets (
    key BYTEA NOT NULL,
    tokens DOUBLE PRECISION NOT NULL,
    counted_at DOUBLE PRECISION NOT NULL,
    accepted BOOLEAN NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT fallback_buckets_pkey PRIMARY KEY (key),
    CONSTRAINT fallback_buckets_key_check CHECK (octet_length(key) = 32)
);

CREATE UNLOGGED TABLE fallback_entries (
    key BYTEA NOT NULL,
    value TEXT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT fallback_entries_pkey PRIMARY KEY (key),
    CONSTRAINT fallback_entries_key_check CHECK (octet_length(key) = 32)
);
