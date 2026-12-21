-- The two-factor recovery codes of a user. `code_hash` is an Argon2id hash of the lower-cased code; a code is
-- spent by one conditional UPDATE of `used_at`, so of several parallel uses exactly one wins. `user_id` is a
-- logical reference: the user context has no foreign keys between its tables.
CREATE TABLE recovery_codes (
    id VARCHAR(64) NOT NULL,
    user_id VARCHAR(255) NOT NULL,
    code_hash TEXT NOT NULL,
    used_at TIMESTAMPTZ,
    CONSTRAINT recovery_codes_pkey PRIMARY KEY (id)
);

CREATE INDEX idx_recovery_codes_user_used ON recovery_codes (user_id, used_at);
CREATE INDEX idx_recovery_codes_used_at ON recovery_codes (used_at);
