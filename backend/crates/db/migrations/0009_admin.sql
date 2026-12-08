-- Operator tooling (Phase 11, D47): global sanctions, trade reversal, report resolution.

-- Global sanctions set by `admin-cli`. Active while not lifted and `until` is NULL (permanent)
-- or in the future. `ban` blocks sign-in and every session; `mute` blocks sending chat;
-- `market_freeze` blocks listing, buying and cancelling.
CREATE TABLE user_sanctions (
    id          uuid PRIMARY KEY,
    user_id     uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind        text NOT NULL CHECK (kind IN ('ban', 'mute', 'market_freeze')),
    reason      varchar(500) NOT NULL,
    until       timestamptz,
    created_by  text NOT NULL,
    created_at  timestamptz NOT NULL,
    lifted_at   timestamptz,
    lifted_by   text,
    lift_reason varchar(500),
    CHECK (until IS NULL OR until > created_at)
);
CREATE INDEX user_sanctions_live_idx ON user_sanctions (user_id, kind) WHERE lifted_at IS NULL;

-- A trade can be reversed once, by an operator.
ALTER TABLE market_trades
    ADD COLUMN reversed_at timestamptz,
    ADD COLUMN reversed_by text;

-- How an operator closed a report.
ALTER TABLE chat_reports
    ADD COLUMN closed_at  timestamptz,
    ADD COLUMN closed_by  text,
    ADD COLUMN resolution text CHECK (resolution IN ('dismissed', 'message_deleted', 'sanctioned')),
    ADD CONSTRAINT chat_reports_closed_check
        CHECK ((status = 'open') = (closed_at IS NULL));
