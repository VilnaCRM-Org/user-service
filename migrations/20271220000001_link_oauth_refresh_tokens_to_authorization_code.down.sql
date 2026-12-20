ALTER TABLE oauth2_authorization_codes
    DROP COLUMN IF EXISTS replayed;
DROP INDEX IF EXISTS oauth2_refresh_tokens_authorization_code_idx;
ALTER TABLE oauth2_refresh_tokens
    DROP COLUMN IF EXISTS authorization_code;
