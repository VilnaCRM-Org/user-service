ALTER TABLE oauth2_authorization_codes
    DROP COLUMN IF EXISTS replayed;
ALTER TABLE oauth2_refresh_tokens
    DROP COLUMN IF EXISTS authorization_code;
