-- The pending e-mail changes. Only the SHA-256 digests of the two tokens are stored: the confirmation
-- token (mailed to the new address) and the cancellation token (mailed to the old one) exist in their
-- mails alone. `user_id` is a logical reference (the user context has no foreign keys between its tables)
-- and is unique: an account has at most one request, and a newer one replaces the older one. `request_seq`
-- is the value of `users.email_change_seq` that the store assigned under the lock of the user row when it
-- wrote the request; a request is current only while the counter has that value, and a request with a
-- lower value never replaces a stored one. A token is single-use: settling takes the row with one
-- `DELETE .. RETURNING`, so of several parallel confirmations exactly one finds it.
CREATE TABLE email_change_requests (
    confirmation_token_hash CHAR(64) NOT NULL,
    cancellation_token_hash CHAR(64) NOT NULL,
    user_id VARCHAR(255) NOT NULL,
    old_email VARCHAR(255) NOT NULL,
    new_email VARCHAR(255) NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    request_seq BIGINT NOT NULL,
    CONSTRAINT email_change_requests_pkey PRIMARY KEY (confirmation_token_hash)
);

CREATE UNIQUE INDEX uniq_email_change_requests_cancellation_token_hash ON email_change_requests (cancellation_token_hash);
CREATE UNIQUE INDEX uniq_email_change_requests_user_id ON email_change_requests (user_id);
CREATE INDEX idx_email_change_requests_expires_at ON email_change_requests (expires_at);
