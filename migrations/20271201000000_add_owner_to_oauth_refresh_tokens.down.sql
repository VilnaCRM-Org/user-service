DROP INDEX IF EXISTS oauth2_refresh_tokens_user_identifier_idx;
DROP INDEX IF EXISTS oauth2_refresh_tokens_client_idx;
ALTER TABLE oauth2_refresh_tokens
    DROP COLUMN IF EXISTS user_identifier,
    DROP COLUMN IF EXISTS client;
