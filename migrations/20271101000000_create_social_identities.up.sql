-- The provider accounts that users linked, and the record of the links that users removed.
-- `user_id` is a logical reference: the user context has no foreign keys between its tables; the
-- rows of a user are removed by the deletion cleanup of the social context.
-- A provider account belongs to one user and a user has one account per provider, so a parallel
-- second link of either kind is rejected by the database and mapped to its refusal by the name of
-- the constraint.
CREATE TABLE social_identities (
    id VARCHAR(64) NOT NULL,
    provider VARCHAR(32) NOT NULL,
    provider_id VARCHAR(255) NOT NULL,
    user_id VARCHAR(255) NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    last_used_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT social_identities_pkey PRIMARY KEY (id),
    CONSTRAINT uniq_social_identities_provider_account UNIQUE (provider, provider_id),
    CONSTRAINT uniq_social_identities_user_provider UNIQUE (user_id, provider)
);

-- The tombstone of an unlink: one per user and provider account. It stops a later sign-in with the
-- same provider account from silently attaching it to the same user again; the first unlink wins,
-- so an upsert that finds the row keeps it.
CREATE TABLE social_identity_unlinks (
    id VARCHAR(64) NOT NULL,
    provider VARCHAR(32) NOT NULL,
    provider_id VARCHAR(255) NOT NULL,
    user_id VARCHAR(255) NOT NULL,
    unlinked_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT social_identity_unlinks_pkey PRIMARY KEY (id),
    CONSTRAINT uniq_social_identity_unlinks_account UNIQUE (user_id, provider, provider_id)
);
