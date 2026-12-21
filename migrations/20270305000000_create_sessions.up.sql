-- The sessions of signed-in users, their refresh tokens and the pending second-factor steps.
--
-- Every guard of rotation, revocation and the second-factor hand-off is one conditional UPDATE or DELETE
-- whose affected-row count says who won, so no table needs a version column. A row that ended is rejected
-- by the expiry predicate of the query, whether or not the reaper removed it yet.
CREATE TABLE auth_sessions (
    id VARCHAR(64) NOT NULL,
    user_id VARCHAR(255) NOT NULL,
    ip_address VARCHAR(64) NOT NULL,
    user_agent TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    revoked_reason VARCHAR(64),
    remember_me BOOLEAN NOT NULL DEFAULT false,
    CONSTRAINT auth_sessions_pkey PRIMARY KEY (id)
);

CREATE INDEX idx_auth_sessions_user_revoked ON auth_sessions (user_id, revoked_at);
CREATE INDEX idx_auth_sessions_expires_at ON auth_sessions (expires_at);
CREATE INDEX idx_auth_sessions_revoked_at ON auth_sessions (revoked_at);

-- `user_id` is copied from the session when the row is written; it is NULL only for a row whose session
-- is gone, which can never be used.
CREATE TABLE auth_refresh_tokens (
    id VARCHAR(64) NOT NULL,
    session_id VARCHAR(64) NOT NULL,
    user_id VARCHAR(255),
    token_hash CHAR(64) NOT NULL,
    rotated_at TIMESTAMPTZ,
    grace_used BOOLEAN NOT NULL DEFAULT false,
    revoked_at TIMESTAMPTZ,
    revoked_reason VARCHAR(64),
    expires_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT auth_refresh_tokens_pkey PRIMARY KEY (id),
    CONSTRAINT uniq_auth_refresh_tokens_token_hash UNIQUE (token_hash)
);

CREATE INDEX idx_auth_refresh_tokens_session_revoked ON auth_refresh_tokens (session_id, revoked_at);
CREATE INDEX idx_auth_refresh_tokens_user_id ON auth_refresh_tokens (user_id);
CREATE INDEX idx_auth_refresh_tokens_expires_at ON auth_refresh_tokens (expires_at);

CREATE TABLE pending_two_factor (
    id VARCHAR(64) NOT NULL,
    user_id VARCHAR(255) NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    remember_me BOOLEAN NOT NULL DEFAULT false,
    failed_attempts INTEGER NOT NULL DEFAULT 0,
    CONSTRAINT pending_two_factor_pkey PRIMARY KEY (id)
);

CREATE INDEX idx_pending_two_factor_user_id ON pending_two_factor (user_id);
CREATE INDEX idx_pending_two_factor_expires_at ON pending_two_factor (expires_at);
