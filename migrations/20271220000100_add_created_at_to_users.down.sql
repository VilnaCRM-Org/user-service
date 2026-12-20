DROP INDEX IF EXISTS idx_users_unconfirmed_created_at;
ALTER TABLE users
    DROP COLUMN IF EXISTS created_at;
