-- Storage parameters of the tables that churn. ALTER TABLE ... SET (storage parameters) takes SHARE UPDATE EXCLUSIVE
-- (it blocks no read or write), rewrites nothing and is transactional.
--
-- fillfactor 85 leaves room on a page for the updated version of a row, so an UPDATE that touches no indexed
-- column is a HOT update: mail claim/renew 0% -> 87% HOT, refresh-token rotation 0% -> 78% HOT (measured). It
-- applies to pages filled after the change; existing pages are not rewritten.
--
-- outbox_messages gets fillfactor 85 for the leased-claim relay (ADR 0013), which UPDATEs each row twice: the claim
-- stamps claim_token and claimed_until, which no index holds, so it can be a HOT update when the page has room; the
-- mark sets published_at, which the partial indexes use, so it never is. Measured on 100k rows over claim+mark
-- cycles: 2.3% HOT at fillfactor 100, 11.7% at 85 (the ceiling is 50%).
--
-- The autovacuum factors replace the default 0.2, which waits for a fifth of the table to be dead (1M tuples on
-- 5M password-reset tokens) before a vacuum starts.
ALTER TABLE mail_deliveries SET (
    fillfactor = 85,
    autovacuum_vacuum_scale_factor = 0.02,
    autovacuum_vacuum_threshold = 2000,
    autovacuum_analyze_scale_factor = 0.02
);
ALTER TABLE auth_refresh_tokens SET (
    fillfactor = 85,
    autovacuum_vacuum_scale_factor = 0.02,
    autovacuum_vacuum_threshold = 5000
);
ALTER TABLE pending_two_factor SET (
    autovacuum_vacuum_scale_factor = 0.0,
    autovacuum_vacuum_threshold = 2000
);
ALTER TABLE users SET (
    autovacuum_vacuum_scale_factor = 0.05,
    autovacuum_analyze_scale_factor = 0.02
);
ALTER TABLE auth_sessions SET (
    autovacuum_vacuum_scale_factor = 0.02,
    autovacuum_vacuum_threshold = 5000
);
ALTER TABLE password_reset_tokens SET (
    autovacuum_vacuum_scale_factor = 0.02,
    autovacuum_vacuum_threshold = 10000,
    autovacuum_vacuum_insert_scale_factor = 0.05
);
ALTER TABLE outbox_messages SET (
    fillfactor = 85,
    autovacuum_vacuum_scale_factor = 0.02,
    autovacuum_vacuum_threshold = 5000,
    autovacuum_vacuum_insert_scale_factor = 0.02
);
ALTER TABLE processed_messages SET (
    autovacuum_vacuum_scale_factor = 0.02,
    autovacuum_vacuum_threshold = 5000
);
ALTER TABLE oauth2_access_tokens SET (
    autovacuum_vacuum_scale_factor = 0.02,
    autovacuum_vacuum_threshold = 5000
);
ALTER TABLE oauth2_refresh_tokens SET (
    autovacuum_vacuum_scale_factor = 0.02,
    autovacuum_vacuum_threshold = 5000
);
ALTER TABLE oauth2_authorization_codes SET (
    autovacuum_vacuum_scale_factor = 0.02,
    autovacuum_vacuum_threshold = 5000
);
