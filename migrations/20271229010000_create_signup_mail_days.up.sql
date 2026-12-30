-- How many sign-up mails (the confirmation mail of a new account and its resends) were ordered on each day in UTC. The
-- transaction that orders a mail adds it here, so that no more than SIGNUP_MAIL_DAILY_LIMIT are ordered in a day. A row is a
-- day and a number: it names no account, address or client.
CREATE TABLE signup_mail_days (
    day DATE NOT NULL,
    ordered INTEGER NOT NULL,
    CONSTRAINT signup_mail_days_pkey PRIMARY KEY (day),
    CONSTRAINT signup_mail_days_ordered_check CHECK (ordered >= 0)
);
