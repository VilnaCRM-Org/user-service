-- What the rate limiters, the lockouts and the social sign-in keep while Valkey does not answer (ADR 0014). Both tables
-- are UNLOGGED: a write waits neither for the disk nor for a standby server, and a crash or a failover empties them. A key
-- is a SHA-256, never an address, an e-mail or a state. `service reap` deletes the rows past expires_at.
--
-- No index holds a column that an update changes, and half of each page stays free, so that the updates of a busy bucket
-- stay on its page (HOT) and are pruned there. The tables are small, so vacuum starts after a fixed number of dead rows.
CREATE UNLOGGED TABLE fallback_buckets (
    key BYTEA NOT NULL,
    tokens DOUBLE PRECISION NOT NULL,
    counted_at DOUBLE PRECISION NOT NULL,
    accepted BOOLEAN NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT fallback_buckets_pkey PRIMARY KEY (key),
    CONSTRAINT fallback_buckets_key_check CHECK (octet_length(key) = 32)
) WITH (fillfactor = 50, autovacuum_vacuum_scale_factor = 0, autovacuum_vacuum_threshold = 5000);

CREATE UNLOGGED TABLE fallback_entries (
    key BYTEA NOT NULL,
    value TEXT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT fallback_entries_pkey PRIMARY KEY (key),
    CONSTRAINT fallback_entries_key_check CHECK (octet_length(key) = 32)
) WITH (fillfactor = 50, autovacuum_vacuum_scale_factor = 0, autovacuum_vacuum_threshold = 5000);
