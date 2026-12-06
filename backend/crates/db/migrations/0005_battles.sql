-- Stored fights for replay (GAME_DESIGN combat, D37). `report` is the whole BattleReport
-- (log included); the columns are for queries and retention.
CREATE TABLE battles (
    id           uuid PRIMARY KEY,
    user_id      uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    biome        text NOT NULL,
    difficulty   text NOT NULL,
    monster      text NOT NULL,
    seed         bigint NOT NULL,
    won          boolean NOT NULL,
    energy_spent integer NOT NULL CHECK (energy_spent >= 0),
    gold         bigint NOT NULL CHECK (gold >= 0),
    xp           bigint NOT NULL CHECK (xp >= 0),
    report       jsonb NOT NULL,
    created_at   timestamptz NOT NULL
);
CREATE INDEX battles_user_created_idx ON battles (user_id, created_at DESC);
CREATE INDEX battles_created_idx ON battles (created_at);
