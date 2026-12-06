-- Friends (GAME_DESIGN §12, D39) and leaderboard keyset paging (§10).

-- A request row exists only while it is pending: accepting, declining or cancelling deletes it.
CREATE TABLE friend_requests (
    id         uuid PRIMARY KEY,
    from_id    uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    to_id      uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL,
    UNIQUE (from_id, to_id),
    CHECK (from_id <> to_id)
);
CREATE INDEX friend_requests_to_idx ON friend_requests (to_id);

CREATE TABLE friendships (
    user_low  uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    user_high uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    since     timestamptz NOT NULL,
    PRIMARY KEY (user_low, user_high),
    CHECK (user_low < user_high)
);
CREATE INDEX friendships_high_idx ON friendships (user_high);

-- user_id makes the order total, so pages chain without gaps or repeats.
DROP INDEX player_rank_order_idx;
CREATE INDEX player_rank_order_idx ON player_rank (total_level DESC, total_xp DESC, reached_at, user_id);
