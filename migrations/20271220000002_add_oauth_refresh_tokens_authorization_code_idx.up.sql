-- no-transaction
-- A second redemption of an authorization code finds the refresh tokens that came of it by this column.
-- The marker on the first line makes sqlx run the file outside a transaction, which CREATE INDEX CONCURRENTLY
-- needs (it takes SHARE UPDATE EXCLUSIVE and blocks neither reads nor writes). One statement per file: sqlx sends a
-- no-transaction file as one simple query, and several statements would make it an implicit transaction.
-- A build that fails leaves an INVALID index, which IF NOT EXISTS would then skip: drop it before a retry.
CREATE INDEX CONCURRENTLY IF NOT EXISTS oauth2_refresh_tokens_authorization_code_idx ON oauth2_refresh_tokens (authorization_code);
