-- Counts the changes that end every credential that was issued for an account. A token request
-- reads it before it claims a token or a code and again after it stored its new tokens. The column
-- has a constant default: the statement changes the catalogue only, and an instance that does not
-- know the column keeps working.
ALTER TABLE users ADD COLUMN credentials_epoch BIGINT NOT NULL DEFAULT 0;
