-- A refresh token names its client and its user itself. Until now it reached them through its access
-- token, and that link is set to NULL when the access token is reaped (or never exists when access
-- tokens are not persisted), so the revocation of a user or of a client missed the refresh token and
-- it stayed usable. The columns are nullable: a record that predates them is backfilled from its
-- access token when that one is still there.
ALTER TABLE oauth2_refresh_tokens
    ADD COLUMN client VARCHAR(32),
    ADD COLUMN user_identifier VARCHAR(255);

UPDATE oauth2_refresh_tokens AS refresh
SET client = access.client, user_identifier = access.user_identifier
FROM oauth2_access_tokens AS access
WHERE refresh.access_token = access.identifier;

CREATE INDEX oauth2_refresh_tokens_client_idx ON oauth2_refresh_tokens (client);
CREATE INDEX oauth2_refresh_tokens_user_identifier_idx ON oauth2_refresh_tokens (user_identifier);
