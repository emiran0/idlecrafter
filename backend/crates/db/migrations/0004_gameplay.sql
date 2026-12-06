-- Player state, rank projection, idempotency keys and the outbox (docs/BACKEND.md §5, D35).

-- The engine's whole PlayerState as jsonb. gold and energy are copied out so the database
-- itself refuses negative values.
CREATE TABLE players (
    user_id    uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    state      jsonb NOT NULL,
    gold       bigint NOT NULL CHECK (gold >= 0),
    energy     bigint NOT NULL CHECK (energy >= 0),
    version    bigint NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

-- Leaderboard projection (GAME_DESIGN §10), written in the same transaction as players.
CREATE TABLE player_rank (
    user_id     uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    total_level bigint NOT NULL CHECK (total_level >= 0),
    total_xp    bigint NOT NULL CHECK (total_xp >= 0),
    reached_at  timestamptz NOT NULL
);
CREATE INDEX player_rank_order_idx ON player_rank (total_level DESC, total_xp DESC, reached_at);

-- Replayed responses for `Idempotency-Key` (24 h).
CREATE TABLE idempotency_keys (
    user_id      uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    key          uuid NOT NULL,
    request_hash bytea NOT NULL,
    status       smallint NOT NULL,
    response     jsonb NOT NULL,
    created_at   timestamptz NOT NULL,
    PRIMARY KEY (user_id, key)
);
CREATE INDEX idempotency_keys_created_idx ON idempotency_keys (created_at);

-- Events that must leave the process (WS push, Phase 8), written in the same transaction.
CREATE TABLE outbox (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    topic        text NOT NULL,
    payload      jsonb NOT NULL,
    created_at   timestamptz NOT NULL,
    delivered_at timestamptz
);
CREATE INDEX outbox_pending_idx ON outbox (id) WHERE delivered_at IS NULL;
