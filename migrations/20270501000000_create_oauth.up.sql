-- The OAuth 2 authorization server: the client registry, the access tokens, the authorization codes and
-- the refresh tokens (the League model of the PHP service, flattened to four tables).
--
-- The only foreign key is `oauth2_refresh_tokens.access_token`, set to NULL when its access token is
-- removed. Tokens and codes name their client without a foreign key and without a cascade: removing a
-- client leaves its tokens valid until they expire. Tokens and codes name their user by
-- `user_identifier`, the e-mail of the user, as the PHP model does.
CREATE TABLE oauth2_clients (
    identifier VARCHAR(32) NOT NULL,
    name TEXT NOT NULL,
    -- The SHA-256 digest of the secret; NULL for a public client. A clear-text secret cannot be stored.
    secret VARCHAR(64),
    redirect_uris JSONB,
    grants JSONB,
    scopes JSONB,
    active BOOLEAN NOT NULL,
    allow_plain_text_pkce BOOLEAN NOT NULL,
    CONSTRAINT oauth2_clients_pkey PRIMARY KEY (identifier),
    CONSTRAINT oauth2_clients_secret_is_digest CHECK (secret IS NULL OR secret ~ '^[0-9a-f]{64}$')
);

CREATE INDEX oauth2_clients_active_idx ON oauth2_clients (active);

CREATE TABLE oauth2_access_tokens (
    identifier VARCHAR(80) NOT NULL,
    expiry TIMESTAMPTZ NOT NULL,
    user_identifier VARCHAR(255),
    revoked BOOLEAN NOT NULL DEFAULT FALSE,
    scopes JSONB,
    client VARCHAR(32) NOT NULL,
    CONSTRAINT oauth2_access_tokens_pkey PRIMARY KEY (identifier)
);

CREATE INDEX oauth2_access_tokens_expiry_idx ON oauth2_access_tokens (expiry);
CREATE INDEX oauth2_access_tokens_user_identifier_idx ON oauth2_access_tokens (user_identifier);
CREATE INDEX oauth2_access_tokens_client_idx ON oauth2_access_tokens (client);

CREATE TABLE oauth2_authorization_codes (
    identifier VARCHAR(80) NOT NULL,
    expiry TIMESTAMPTZ NOT NULL,
    user_identifier VARCHAR(255),
    revoked BOOLEAN NOT NULL DEFAULT FALSE,
    scopes JSONB,
    client VARCHAR(32) NOT NULL,
    CONSTRAINT oauth2_authorization_codes_pkey PRIMARY KEY (identifier)
);

CREATE INDEX oauth2_authorization_codes_expiry_idx ON oauth2_authorization_codes (expiry);
CREATE INDEX oauth2_authorization_codes_user_identifier_idx ON oauth2_authorization_codes (user_identifier);
CREATE INDEX oauth2_authorization_codes_client_idx ON oauth2_authorization_codes (client);

CREATE TABLE oauth2_refresh_tokens (
    identifier VARCHAR(80) NOT NULL,
    expiry TIMESTAMPTZ NOT NULL,
    revoked BOOLEAN NOT NULL DEFAULT FALSE,
    access_token VARCHAR(80),
    CONSTRAINT oauth2_refresh_tokens_pkey PRIMARY KEY (identifier),
    CONSTRAINT oauth2_refresh_tokens_access_token_fkey FOREIGN KEY (access_token)
        REFERENCES oauth2_access_tokens (identifier) ON DELETE SET NULL
);

CREATE INDEX oauth2_refresh_tokens_expiry_idx ON oauth2_refresh_tokens (expiry);
CREATE INDEX oauth2_refresh_tokens_access_token_idx ON oauth2_refresh_tokens (access_token);
