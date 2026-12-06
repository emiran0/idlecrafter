-- Realtime: chat, personal mutes, reports and WebSocket tickets (BACKEND §4–5, D41).

CREATE TABLE chat_messages (
    id         bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    user_id    uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    body       varchar(300) NOT NULL,
    created_at timestamptz NOT NULL,
    deleted_at timestamptz
);
CREATE INDEX chat_messages_live_idx ON chat_messages (id DESC) WHERE deleted_at IS NULL;
CREATE INDEX chat_messages_user_idx ON chat_messages (user_id);
CREATE INDEX chat_messages_created_idx ON chat_messages (created_at);

-- `user_id` hides `muted_user_id`'s messages from themself, on every device.
CREATE TABLE chat_mutes (
    user_id       uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    muted_user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at    timestamptz NOT NULL,
    PRIMARY KEY (user_id, muted_user_id),
    CHECK (user_id <> muted_user_id)
);
CREATE INDEX chat_mutes_muted_idx ON chat_mutes (muted_user_id);

-- The admin queue (Phase 11 admin-cli). A message under an open report survives the chat purge.
CREATE TABLE chat_reports (
    id          uuid PRIMARY KEY,
    message_id  bigint NOT NULL REFERENCES chat_messages (id) ON DELETE CASCADE,
    reporter_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    reason      text NOT NULL CHECK (reason IN ('spam', 'abuse', 'other')),
    note        varchar(300),
    status      text NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'closed')),
    created_at  timestamptz NOT NULL,
    UNIQUE (message_id, reporter_id)
);
CREATE INDEX chat_reports_open_idx ON chat_reports (message_id) WHERE status = 'open';

-- Single-use, 30 s tickets for `GET /ws` (the token never travels in a URL).
CREATE TABLE ws_tickets (
    hash       bytea PRIMARY KEY,
    user_id    uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    session_id uuid NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
    expires_at timestamptz NOT NULL
);
CREATE INDEX ws_tickets_expires_idx ON ws_tickets (expires_at);
