-- How many of the mails that signup_mail_days counts were ordered for one address in a day in UTC, so that nobody can fill
-- the mailbox of somebody else. The digest is an HMAC of the day and the address under a key of the service: the row holds
-- no address, and the rows of two days cannot be linked. The reaper removes a row once its day is over.
CREATE TABLE signup_mail_recipients (
    digest BYTEA NOT NULL,
    ordered INTEGER NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT signup_mail_recipients_pkey PRIMARY KEY (digest),
    CONSTRAINT signup_mail_recipients_ordered_check CHECK (ordered > 0)
);

CREATE INDEX signup_mail_recipients_expires_at_idx ON signup_mail_recipients (expires_at);
