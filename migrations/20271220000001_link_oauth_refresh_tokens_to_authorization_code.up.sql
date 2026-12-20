-- A refresh token names the authorization code it was issued from, and a rotated refresh token
-- inherits the link, so a second redemption of the code can revoke the whole chain that came of it
-- (RFC 6749 section 4.1.2, RFC 9700 section 4.5): the refresh tokens, and through their access
-- tokens the access tokens. The column is nullable: a token that predates it, or that was not issued
-- from a code, has no link and is never revoked this way.
--
-- `replayed` marks a code that was redeemed again. The marker is written before anything is revoked;
-- a redemption that stored its tokens reads it afterwards and revokes them when it is set, so a
-- redemption that raced the replay cannot leave valid tokens behind.
ALTER TABLE oauth2_refresh_tokens
    ADD COLUMN authorization_code VARCHAR(80);

CREATE INDEX oauth2_refresh_tokens_authorization_code_idx ON oauth2_refresh_tokens (authorization_code);

ALTER TABLE oauth2_authorization_codes
    ADD COLUMN replayed BOOLEAN NOT NULL DEFAULT FALSE;
