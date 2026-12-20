-- The instant an account row was created, which the reaper of unconfirmed accounts reads
-- (UNCONFIRMED_ACCOUNT_TTL, security finding SEC-19). The column never changes after the insert: the
-- upsert of a user does not write it. Rows that exist when the migration runs get the instant of the
-- migration, so the oldest unconfirmed account is reaped one TTL after the deployment, never earlier.
-- The partial index that serves the reaper is built concurrently by 20271220000101.
ALTER TABLE users
    ADD COLUMN created_at TIMESTAMPTZ NOT NULL DEFAULT now();
