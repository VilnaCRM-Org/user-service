-- The generation of the refresh-token family of a user at a client. The revocation of a family bumps
-- it before it revokes anything; a refresh that rotated the family reads it before the rotation and
-- again once its new tokens are stored, and revokes them when it moved: a concurrent reuse of the
-- rotated token revoked the family while the new tokens did not exist yet.
CREATE TABLE oauth2_family_generations (
    user_identifier VARCHAR(255) NOT NULL,
    client VARCHAR(32) NOT NULL,
    generation BIGINT NOT NULL,
    CONSTRAINT oauth2_family_generations_pkey PRIMARY KEY (user_identifier, client)
);
