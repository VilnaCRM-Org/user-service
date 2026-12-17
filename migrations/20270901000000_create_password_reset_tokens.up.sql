-- The password-reset tokens. Only the SHA-256 digest of a token is stored: the token itself exists in the
-- mail alone, and a stored digest submitted as a token matches nothing because the candidate is hashed
-- before the lookup. `user_id` is a logical reference (the user context has no foreign keys between its
-- tables) and is not unique: every request of a known address issues a new token and the earlier ones stay
-- valid until they are used or expire. `is_used` makes a token single-use: the confirmation consumes it with
-- one conditional update (`WHERE is_used = false`), so two concurrent confirmations never both win.
CREATE TABLE password_reset_tokens (
    token_hash CHAR(64) NOT NULL,
    user_id VARCHAR(255) NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    is_used BOOLEAN NOT NULL DEFAULT FALSE,
    CONSTRAINT password_reset_tokens_pkey PRIMARY KEY (token_hash)
);

CREATE INDEX idx_password_reset_tokens_user_id ON password_reset_tokens (user_id);
CREATE INDEX idx_password_reset_tokens_expires_at ON password_reset_tokens (expires_at);
CREATE INDEX idx_password_reset_tokens_created_at ON password_reset_tokens (created_at);
CREATE INDEX idx_password_reset_tokens_user_used_expires ON password_reset_tokens (user_id, is_used, expires_at);
