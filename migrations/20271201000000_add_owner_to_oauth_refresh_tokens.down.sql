ALTER TABLE oauth2_refresh_tokens
    DROP COLUMN IF EXISTS user_identifier,
    DROP COLUMN IF EXISTS client;
