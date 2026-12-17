-- The e-mail confirmation tokens. Only the SHA-256 digest of a token is stored: the token itself exists in the
-- mail alone. `user_id` is unique (an account has one live token, which a resend replaces) and is a logical
-- reference: the user context has no foreign keys between its tables. `email` is the address the token was
-- issued for, so that a token stops confirming once the address changed. `times_sent` and
-- `allowed_to_send_after` hold the resend backoff.
CREATE TABLE confirmation_tokens (
    token_hash CHAR(64) NOT NULL,
    user_id VARCHAR(255) NOT NULL,
    email VARCHAR(255) NOT NULL,
    times_sent INTEGER NOT NULL,
    allowed_to_send_after TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT confirmation_tokens_pkey PRIMARY KEY (token_hash),
    CONSTRAINT uniq_confirmation_tokens_user_id UNIQUE (user_id)
);

CREATE INDEX idx_confirmation_tokens_expires_at ON confirmation_tokens (expires_at);
