-- The fingerprint of each application key that this database was first used with: the keys that sign the access tokens,
-- name the resource owners of the OAuth tokens, encrypt the OAuth codes and refresh tokens, and encrypt the two-factor
-- secrets. `service serve` compares its keys with the rows and stops on another one (docs/secrets.md, Key change
-- detection). A row holds a SHA-256 that is separated by the name of the key, never a key.
CREATE TABLE key_fingerprints (
    name VARCHAR(64) NOT NULL,
    fingerprint CHAR(64) NOT NULL,
    recorded_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT key_fingerprints_pkey PRIMARY KEY (name),
    CONSTRAINT key_fingerprints_fingerprint_check CHECK (fingerprint ~ '^[0-9a-f]{64}$')
);
