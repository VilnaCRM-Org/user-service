-- The users table. `normalized_email` is the trimmed, lower-case address: the partial unique index
-- makes two registrations of one address in different case race to one winner, and the repository maps
-- the violation by the name of the index. `has_password` is NULL for an account whose state is unknown
-- (it reads as true). `email_change_seq` is the sequence of the latest e-mail change request, written
-- by the e-mail change flow.
CREATE TABLE users (
    id UUID NOT NULL,
    email VARCHAR(255) NOT NULL,
    normalized_email VARCHAR(255) NOT NULL,
    initials VARCHAR(255) NOT NULL,
    password VARCHAR(255) NOT NULL,
    confirmed BOOLEAN NOT NULL DEFAULT false,
    two_factor_enabled BOOLEAN NOT NULL DEFAULT false,
    two_factor_secret TEXT,
    last_accepted_totp_timestep BIGINT,
    has_password BOOLEAN,
    pending_email VARCHAR(255),
    avatar_key VARCHAR(255),
    email_change_seq BIGINT NOT NULL DEFAULT 0,
    CONSTRAINT users_pkey PRIMARY KEY (id)
);

CREATE UNIQUE INDEX uniq_users_normalized_email ON users (normalized_email) WHERE normalized_email <> '';
CREATE INDEX idx_users_email ON users (email);
CREATE INDEX idx_users_initials_id ON users (initials, id);
CREATE INDEX idx_users_confirmed_id ON users (confirmed, id);
