-- A refresh token names its client and its user itself. Until now it reached them through its access
-- token, and that link is set to NULL when the access token is reaped (or never exists when access
-- tokens are not persisted), so the revocation of a user or of a client missed the refresh token and
-- it stayed usable. The columns are nullable: a record that predates them is backfilled from its
-- access token when that one is still there (20271201000100), and the indexes are built concurrently
-- (20271201000200 and 20271201000300), so this migration only adds the columns, a change of the catalog.
ALTER TABLE oauth2_refresh_tokens
    ADD COLUMN client VARCHAR(32),
    ADD COLUMN user_identifier VARCHAR(255);
