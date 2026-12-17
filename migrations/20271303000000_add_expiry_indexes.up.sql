-- The reaper (`service reap`, story 13.3) deletes the rows whose time to live has passed, and it finds them by
-- the column below. Every one of these columns already has an index from the migration that created its table;
-- `IF NOT EXISTS` makes this migration a guard that holds the contract when one of those migrations is amended,
-- and it never builds an index twice. A plain `CREATE INDEX` (not `CONCURRENTLY`) is the rule of this directory:
-- sqlx runs each migration in a transaction, `CONCURRENTLY` cannot, and the statement is a no-op here.
--
-- Reads never depend on the reaper: every query rejects an expired row by its own predicate.
CREATE INDEX IF NOT EXISTS idx_auth_sessions_expires_at ON auth_sessions (expires_at);
CREATE INDEX IF NOT EXISTS idx_auth_refresh_tokens_expires_at ON auth_refresh_tokens (expires_at);
CREATE INDEX IF NOT EXISTS idx_pending_two_factor_expires_at ON pending_two_factor (expires_at);
CREATE INDEX IF NOT EXISTS idx_password_reset_tokens_expires_at ON password_reset_tokens (expires_at);
CREATE INDEX IF NOT EXISTS idx_email_change_requests_expires_at ON email_change_requests (expires_at);
CREATE INDEX IF NOT EXISTS idx_confirmation_tokens_expires_at ON confirmation_tokens (expires_at);
CREATE INDEX IF NOT EXISTS idx_passkey_challenges_expires_at ON passkey_challenges (expires_at);
CREATE INDEX IF NOT EXISTS idx_recovery_codes_used_at ON recovery_codes (used_at);
CREATE INDEX IF NOT EXISTS mail_deliveries_settled_at_idx ON mail_deliveries (settled_at) WHERE settled_at IS NOT NULL;
CREATE INDEX IF NOT EXISTS outbox_messages_published_at_idx ON outbox_messages (published_at) WHERE published_at IS NOT NULL;
CREATE INDEX IF NOT EXISTS processed_messages_expires_at_idx ON processed_messages (expires_at);
CREATE INDEX IF NOT EXISTS oauth2_access_tokens_expiry_idx ON oauth2_access_tokens (expiry);
CREATE INDEX IF NOT EXISTS oauth2_refresh_tokens_expiry_idx ON oauth2_refresh_tokens (expiry);
CREATE INDEX IF NOT EXISTS oauth2_authorization_codes_expiry_idx ON oauth2_authorization_codes (expiry);
