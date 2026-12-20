-- no-transaction
-- The revocation of a client or of a user finds the refresh tokens by `user_identifier`.
-- The marker on the first line makes sqlx run the file outside a transaction, which CREATE INDEX CONCURRENTLY
-- needs (it takes SHARE UPDATE EXCLUSIVE and blocks neither reads nor writes). One statement per file: sqlx sends a
-- no-transaction file as one simple query, and several statements would make it an implicit transaction.
-- A build that fails leaves an INVALID index, which IF NOT EXISTS would then skip: drop it before a retry.
CREATE INDEX CONCURRENTLY IF NOT EXISTS oauth2_refresh_tokens_user_identifier_idx ON oauth2_refresh_tokens (user_identifier);
