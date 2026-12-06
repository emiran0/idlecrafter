-- Accounts, sessions and email codes (docs/BACKEND.md §5, docs/SECURITY.md §2).
CREATE EXTENSION IF NOT EXISTS citext;

CREATE TABLE users (
    id                uuid PRIMARY KEY,
    username          citext NOT NULL UNIQUE CHECK (length(username) BETWEEN 3 AND 64),
    -- NULL once the account is deleted (anonymised).
    email             citext UNIQUE CHECK (length(email) <= 254),
    email_verified_at timestamptz,
    password_hash     text,
    created_at        timestamptz NOT NULL,
    deleted_at        timestamptz,
    CHECK ((deleted_at IS NULL) = (email IS NOT NULL AND password_hash IS NOT NULL))
);

-- One row per issued token pair. A refresh creates a new row in the same family and marks
-- the old one rotated; presenting a rotated refresh token revokes the whole family.
CREATE TABLE sessions (
    id                 uuid PRIMARY KEY,
    user_id            uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    access_hash        bytea NOT NULL UNIQUE,
    access_expires_at  timestamptz NOT NULL,
    refresh_hash       bytea NOT NULL UNIQUE,
    refresh_expires_at timestamptz NOT NULL,
    family_id          uuid NOT NULL,
    rotated_at         timestamptz,
    revoked_at         timestamptz,
    created_at         timestamptz NOT NULL,
    user_agent         varchar(256),
    ip_hash            bytea
);
CREATE INDEX sessions_user_id_idx ON sessions (user_id);
CREATE INDEX sessions_family_id_idx ON sessions (family_id);

CREATE TABLE email_codes (
    id          uuid PRIMARY KEY,
    user_id     uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    purpose     text NOT NULL CHECK (purpose IN ('verify_email', 'password_reset')),
    code_hash   bytea NOT NULL,
    created_at  timestamptz NOT NULL,
    expires_at  timestamptz NOT NULL,
    attempts    int NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    consumed_at timestamptz
);
CREATE INDEX email_codes_user_purpose_idx ON email_codes (user_id, purpose, created_at DESC);
