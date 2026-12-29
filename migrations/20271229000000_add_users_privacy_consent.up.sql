-- Which version of the privacy text the visitor accepted at the sign-up, and when the service recorded it. Both are NULL
-- for an account whose client sent no version, and for every account from before this change. The columns belong to the row
-- of the user, so the deletion of the account removes them with it. The statement changes the catalogue only, and an
-- instance that does not know the columns keeps working.
ALTER TABLE users
    ADD COLUMN privacy_version VARCHAR(64),
    ADD COLUMN privacy_accepted_at TIMESTAMPTZ;
