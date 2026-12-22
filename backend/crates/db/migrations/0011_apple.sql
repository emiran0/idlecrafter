-- Sign in with Apple (D59, docs/BACKEND.md §5). Apple's tokens are never stored.

CREATE TABLE apple_identities (
    -- Apple's stable id of the person for our team (`sub`).
    subject    text PRIMARY KEY CHECK (length(subject) BETWEEN 1 AND 255),
    user_id    uuid NOT NULL UNIQUE REFERENCES users (id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL
);

-- SHA-256 of nonces already used, so an identity token works once. Kept until the token expires.
CREATE TABLE apple_nonces (
    nonce_hash bytea PRIMARY KEY,
    expires_at timestamptz NOT NULL
);

-- Accounts made with Apple have no password. `users.password_hash` then holds `!`, which no
-- password matches: the column's CHECK and the previous release both expect a value there.
