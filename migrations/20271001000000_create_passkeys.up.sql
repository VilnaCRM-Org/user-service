-- The WebAuthn passkeys.
--
-- `passkey_challenges` holds one row per started ceremony. A challenge is claimed by one conditional UPDATE of
-- `consumed_at` (`WHERE consumed_at IS NULL AND expires_at > now`), so of any number of parallel claims exactly one
-- wins before `expires_at` and none wins at or after it. PostgreSQL has no TTL index: the rows past `expires_at`
-- are removed by `PgPasskeyChallenges::purge_expired` (the replacement of the MongoDB TTL index), and the
-- `(expires_at)` index serves that scan. `options` is the `publicKey` JSON sent to the client and `state` the JSON
-- state of the ceremony that the verifier needs to finish it (neither is ever sent back).
CREATE TABLE passkey_challenges (
    id VARCHAR(64) NOT NULL,
    purpose VARCHAR(32) NOT NULL,
    challenge TEXT NOT NULL,
    options TEXT NOT NULL,
    state TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    email VARCHAR(255),
    initials VARCHAR(255),
    display_name VARCHAR(255),
    user_id VARCHAR(255),
    remember_me BOOLEAN NOT NULL DEFAULT FALSE,
    consumed_at TIMESTAMPTZ,
    CONSTRAINT passkey_challenges_pkey PRIMARY KEY (id),
    CONSTRAINT passkey_challenges_purpose_check CHECK (purpose IN ('signup', 'registration', 'authentication'))
);

CREATE INDEX idx_passkey_challenges_user_purpose ON passkey_challenges (user_id, purpose);
CREATE INDEX idx_passkey_challenges_expires_at ON passkey_challenges (expires_at);

-- The credentials of the users. The PHP service kept one serialised `CredentialRecord` per credential
-- (`credential_record`, the JSON of the web-auth/webauthn-lib serializer); here its members are columns, so a
-- row can be imported from PHP and read back without the PHP serializer. The mapping of an imported row:
--
--   PHP `credential_id`                       -> `credential_id` (unpadded base64url, unchanged)
--   record `credentialPublicKey` (base64url)  -> `public_key` (the base64url-decoded COSE_Key CBOR bytes, unchanged)
--   record `counter`                          -> `sign_count`
--   record `transports`                       -> `transports`
--   record `aaguid`                           -> `aaguid`
--   record `attestationType`                  -> `attestation_type`
--   record `backupEligible` / `backupStatus`  -> `backup_eligible` / `backup_status` (absent -> FALSE)
--   record `uvInitialized`                    -> `uv_initialized` (absent -> TRUE: registration required verification)
--   record `userHandle` (base64url)           -> `user_handle` (the base64url-decoded bytes: the UTF-8 user id)
--   PHP `id`, `user_id`, `label`, `created_at`, `last_used_at` -> the same columns
--
-- `user_id` is a logical reference (the user context has no foreign keys between its tables).
CREATE TABLE passkey_credentials (
    id VARCHAR(64) NOT NULL,
    user_id VARCHAR(255) NOT NULL,
    credential_id VARCHAR(1400) NOT NULL,
    public_key BYTEA NOT NULL,
    sign_count BIGINT NOT NULL DEFAULT 0,
    transports TEXT[] NOT NULL DEFAULT '{}',
    aaguid UUID NOT NULL DEFAULT '00000000-0000-0000-0000-000000000000',
    attestation_type VARCHAR(32) NOT NULL DEFAULT 'none',
    backup_eligible BOOLEAN NOT NULL DEFAULT FALSE,
    backup_status BOOLEAN NOT NULL DEFAULT FALSE,
    uv_initialized BOOLEAN NOT NULL DEFAULT TRUE,
    user_handle BYTEA NOT NULL,
    label VARCHAR(255) NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    last_used_at TIMESTAMPTZ,
    CONSTRAINT passkey_credentials_pkey PRIMARY KEY (id),
    CONSTRAINT passkey_credentials_credential_id_key UNIQUE (credential_id),
    CONSTRAINT passkey_credentials_sign_count_check CHECK (sign_count BETWEEN 0 AND 4294967295)
);

CREATE INDEX idx_passkey_credentials_user_id ON passkey_credentials (user_id);
