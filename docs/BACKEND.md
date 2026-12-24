# Backend (Rust)

## 1. Stack

| Concern | Choice |
|---|---|
| Runtime / HTTP / WS | tokio, axum, tower-http (trace, timeout, request-id); body limit from axum |
| Database | PostgreSQL 17, sqlx (offline mode with `.sqlx/` checked in, migrations in `backend/crates/db/migrations`) |
| Serialization | serde, serde_json, toml |
| Validation | domain and `auth` newtypes (D33) |
| Passwords | argon2 (Argon2id, m=19 MiB, t=2, p=1 or stronger) |
| Randomness | rand_chacha (game), `getrandom`/`OsRng` (tokens, codes) |
| Rate limiting | in-house `auth::throttle` (D32) |
| Email | lettre (SMTP, rustls) behind a `Mailer` trait; Resend in prod (D51), `MAILER=log` in dev |
| OpenAPI | utoipa |
| Errors | thiserror (libs), one `ApiError` → RFC 9457 `application/problem+json` |
| Logging | tracing, tracing-subscriber (JSON). No metrics endpoint yet (D52) |
| Config | env vars into one typed `Config` struct; secrets as `secrecy::SecretString` |
| Tests | cargo-nextest, proptest, `#[sqlx::test]`, insta; API tests drive the router with `tower::ServiceExt::oneshot` |
| Lints | `#![forbid(unsafe_code)]`, clippy `pedantic` (sensible allows), `-D warnings` |

Pin versions with `Cargo.lock`. Toolchain pinned in `rust-toolchain.toml`. Adding a dependency needs a reason in the PR and must pass `cargo deny check`.

## 2. Crates

| Crate | Responsibility | Must not |
|---|---|---|
| `domain` | Types (`Gold`, `Quantity`, `Energy`, `Xp`, `Level`, `ContentKey`, `Stats`), `PlayerState`, `settle`, actions, battle sim, events, subscribers | Do IO, async, read the clock, depend on other workspace crates |
| `content` | TOML schemas, loading, validation, `content_version`, icon manifest, `check`/`simulate`/`seed-icons` CLI | Touch the DB |
| `db` | Migrations, repositories (one per aggregate), transaction helpers, outbox | Contain game rules |
| `auth` | Hashing, sessions, email codes, login throttling | Know about game features |
| `api` | Router, middleware, features, OpenAPI, WS gateway, background housekeeping | Contain game rules (call `domain`) |
| `admin-cli` | Operator CLI over `api::admin` (D46): users, sessions, sanctions (ban, mute, market freeze), chat reports, grants and revocations, trade reversal, `mail test` | Be reachable over HTTP |

### Feature module shape (`api/src/features/<name>/`)
```
mod.rs        # pub fn router() -> Router<AppState>
dto.rs        # request/response types (utoipa ToSchema), validation
handlers.rs   # thin: parse → call service → map result
service.rs    # orchestration: tx, load, domain call, persist, events
tests.rs      # integration tests for this feature
```
Features don't import each other. Shared needs go into `domain`, `db` or `api::core`.

## 3. API conventions

- Base path `/v1`. JSON with `snake_case` fields. Timestamps are RFC 3339 UTC. Gold is an integer.
- Auth: `Authorization: Bearer <access_token>`. Tokens are opaque.
- Mutating gameplay endpoints accept `Idempotency-Key` (UUID). Same key and same user within 24 h returns the stored response; the same key with a different request is `422 idempotency_key_reused`. Only successful responses are stored (a refused action left no trace, so retrying it is safe).
- Pagination is cursor-based: `?cursor=&limit=` (limit ≤ 100). The response has `next_cursor`.
- Errors use `problem+json`: `{ type, title, status, code, detail?, request_id }`. `code` is stable and machine-readable (`insufficient_items`, `level_too_low`, `rate_limited`, …). Internal details are never sent.
- Gameplay reads and writes return `{ state, events }`: the full settled state view (no seeds or id counter) and the domain events of the request (D36). Engine refusals use `ActionError::code()`: 404 for `not_found`/`unknown_content`, 422 for `invalid_quantity`/`overflow`, 409 for every other rule. A refused write still persists the settle.
- Every endpoint has a utoipa annotation. `openapi/openapi.json` is regenerated and checked in CI. `openapi.rs` post-processes it for the Swift generator, which silently drops what it doesn't understand (D42, D44): `problem+json` error bodies, a description on every response, operation ids `<tag>_<handler>`, and optional structs as plain `$ref`s. Query structs need `#[into_params(parameter_in = Query)]`.

## 4. Endpoint catalogue (v1)

| Group | Endpoints |
|---|---|
| Auth | `POST /auth/register`, `/auth/login` (`identifier`: email or username; a banned account with the right password gets `403 account_suspended`, D47), `/auth/refresh`, `/auth/logout`, `/auth/logout-all`, `/auth/verify-email`, `/auth/verify-email/resend`, `/auth/password/forgot`, `/auth/password/reset`, `/auth/apple` (`identity_token`, `nonce`, `username` only for a new player after `409 username_required`; connects by verified email; D59) |
| Account | `GET /me` (with `has_password`, `apple_connected`), `POST /me/password`, `DELETE /me` (`password`, or `apple` with a fresh Apple sign-in when connected; D59) |
| State | `GET /me/state` (settled snapshot: gold, energy, inventory, categories (`xp`, `level`, `level_xp`, `next_level_xp`; D50), instances (with their `stats`, the `next_upgrade` cost and the stats after it and, while producing, `next_tick_at` and `tick_seconds`; D60; for producers, `uses_per_minute` and `makes_per_minute`; D67), equipped, producers, queues, active buffs, quests summary, `combat_stats`; D44) |
| Content | `GET /content` (authenticated; ETag = hash of the bundle, weak or strong `If-None-Match` → 304). Body `{ version, config, entries: { <kind>: [...] }, icons: { <icon or scene key>: url } }` (every `[[section]]` of the content files; producers are keyed `<equipment>@<tier>`, consumables by their `item`). Icons at `/assets/<hash>.png`, served by the API (`SERVE_ASSETS=true`) |
| Production | `PATCH /equipment/{id}` `{ enabled }` |
| Crafting | `POST /stations/{id}/jobs` `{ recipe, count }`, `DELETE /stations/{id}/jobs/{job_id}`, `POST /equipment/craft` `{ key, tier, instance? }` (`instance` for tier > 1) |
| Equipment | `POST /equipment/{id}/equip`, `/unequip`, `/upgrade` |
| Inventory | `POST /inventory/sell` `{ item, qty }`, `POST /items/{key}/use` `{ qty }` |
| Combat | `GET /combat/biomes` (settled energy; per biome and difficulty: `unlocked`, current `energy_cost`, multipliers, monster pool), `POST /combat/fights` `{ biome, difficulty }` → `{ state, events, battle }` (the log carries `player_max_hp`/`monster_max_hp` for HP bars, D44), `GET /combat/fights/{id}` (own battles, kept 7 days) |
| Quests | `GET /quests` (settled; `open` with group, `ready`, per-goal `current`/`target`; `claimed` with group), `POST /quests/{key}/claim` → `{ state, events }` |
| Achievements | `GET /achievements` (settled; per achievement: stat `value`, `tiers_reached`, `tiers`, `next_at`) |
| Leaderboard | `GET /leaderboard?cursor=&limit=` (≤ 100, default 50; `{ entries: [{ rank, user_id, username, total_level, total_xp }], next_cursor }`; first page cached 30 s), `GET /leaderboard/me` (`{ rank, total_level, total_xp, players }`, exact) |
| Friends | `GET /friends`, `DELETE /friends/{user_id}`, `GET /friends/requests` (`incoming`, `outgoing`), `POST /friends/requests` `{ username }` (201 pending, or 200 accepted when they had asked you), `POST /friends/requests/{id}/accept`, `/decline`, `DELETE /friends/requests/{id}`. Codes: `user_not_found`, `cannot_friend_self`, `already_friends`, `request_exists`, `friend_limit`, `pending_limit`, `request_not_found`, `not_friends` (D39) |
| Market | `GET /market/listings?item=&cursor=&limit=` (active, cheapest first), `POST /market/listings` `{ item, qty, unit_price }` or `{ instance, unit_price }` → `{ state, events, listing }`, `DELETE /market/listings/{id}` (own, escrow back at once), `POST /market/listings/{id}/buy` `{ qty }` → `{ state, events, trade }`, `GET /market/me` (active listings, recent trades; collects first), `GET /market/history?item=&from=&to=` (daily min/max/avg/volume, ≤ 90 days). Listing and buying need a verified email (D22); listing, buying and cancelling are refused under a market freeze (D47). Codes: `email_not_verified`, `market_frozen`, `untradable`, `price_out_of_range`, `instance_in_use`, `invalid_listing`, `listing_not_found`, `listing_unavailable`, `cannot_buy_own`, `insufficient_quantity`, `insufficient_gold` (D40) |
| Chat | `GET /chat/history?before=&limit=` (≤ 100, default 50; newest first, `next_before`; hides deleted messages and users you muted; each message has the author's `total_level`, also on live `chat.message` frames), `GET /chat/mutes`, `POST /chat/mutes` `{ user_id }` (204, idempotent), `DELETE /chat/mutes/{user_id}` (204, idempotent), `POST /chat/reports` `{ message_id, reason: spam\|abuse\|other, note? }` (201). Sending is over the socket (`chat.send`). Sending and reporting need a verified email (D22); reading doesn't. A global mute refuses sending (D47). Codes: `email_not_verified`, `chat_muted`, `empty_message`, `message_too_long`, `rate_limited`, `cannot_mute_self`, `user_not_found`, `mute_limit`, `message_not_found`, `cannot_report_own`, `already_reported`, `note_too_long`, `invalid_limit` (D41) |
| Realtime | `POST /ws/ticket` → `{ ticket, expires_in }`, then `GET /ws?ticket=` (rate class `ws`: 60 upgrades/min per IP). Refusals: 401 `unauthorized` (missing, used, expired or revoked ticket), 409 `too_many_connections` (5 per user), 503 `server_busy` (`WS_MAX_CONNECTIONS`) |
| Ops | `GET /healthz`, `GET /readyz`. `/metrics` deferred (D52): `METRICS_ADDR` is reserved for it |

### WebSocket protocol
- Getting a ticket needs a normal access token. The ticket is single-use (even if the upgrade then fails), lasts 30 s and is stored hashed (`ws_tickets`), so any instance can accept it.
- Frames are JSON `{ "type": "...", "seq"?: <outbox id>, "data": {...} }`. Server → client: `chat.message { id, user_id, username, body, created_at }`, `chat.deleted { user_id }` (account deleted: drop all their messages), `chat.removed { id }` (one message removed by a moderator, D47), `chat.mute { user_id, muted }` (your mute list changed on another device), `player.event` (the outbox payload: `{ events }` from gameplay, or a `friend_event` / `market_event` note), `ping`, `error { code, detail, retry_after? }`. Client → server: `chat.send { text }`, `pong`. A client frame may carry `"ref"` (≤ 64 chars), echoed on its `error`.
- Delivery is at least once and only to open sockets: drop a repeated `seq`, and resync with `GET /me/state` and `GET /chat/history` after (re)connecting.
- The server pings every `WS_PING_SECS` (25 s). Two unanswered pings close the socket (4000); each ping also re-checks the session, so logout, logout-all, a password change or account deletion close it (4001). Each socket has a bounded queue (`WS_BUFFER`, 256 frames); a full queue kicks that client (close 1008, or a plain disconnect if a write was in flight) and never blocks others. A client frame's handler gets 5 s (`timeout`). Every write has a 10 s timeout. Inbound: text only, ≤ 4 KiB, ≤ 30 frames per 10 s; 10 malformed or unknown frames within 10 s close the socket (1008). Rate-limited sends get `error { code: rate_limited, retry_after }`. Shutdown closes sockets with 1001.
- Fan-out (D41): every realtime message is an `outbox` row written in its writer's transaction, announced with `NOTIFY outbox <id>` (delivered on commit). Each instance has one `LISTEN outbox` task (`api::core::realtime::dispatch`) that fetches the rows and routes them: `player.<uuid>` to that user's sockets, `chat` to everyone except users who muted the sender, `mutes.<uuid>` to that user's sockets (updating their live mute sets). After a lost listener connection it catches up on rows it missed. Client frame types are answered by the feature that registered them (`app.rs`).

## 5. Database schema (core)

Migrations live in `backend/crates/db/migrations/` and run at API startup. Player data is one jsonb document per player plus projections for whatever SQL needs to query (D35). Tables use `snake_case` and `timestamptz`; primary keys are `uuid` (v7) for users and records, `bigint` identity for high-volume rows.

Migrations must stay **backward compatible for one release**: add tables and columns (with defaults) first; drop or rename them in a later release once no deployed binary uses them. `db::migrate` tolerates migrations the binary doesn't know, so the previous release still starts after an automatic rollback (D52).

```
users(id, username citext UNIQUE, email citext UNIQUE NULL, email_verified_at, password_hash NULL,
      created_at, deleted_at)                             -- email + hash are NULL once deleted (D34);
                                                          -- hash is `!` when there is no password (D59)
apple_identities(subject PK, user_id FK UNIQUE, created_at)  -- Apple's `sub`; no Apple tokens stored
apple_nonces(nonce_hash PK, expires_at)                   -- used sign-ins, until their token expires
sessions(id, user_id FK, access_hash UNIQUE, access_expires_at, refresh_hash UNIQUE,
         refresh_expires_at, family_id, rotated_at, revoked_at, created_at, user_agent, ip_hash)
                                                          -- INDEX(user_id), INDEX(family_id)
email_codes(id, user_id FK, purpose, code_hash, created_at, expires_at, attempts, consumed_at)
                                                          -- INDEX(user_id, purpose, created_at DESC)

content_versions(version PK, loaded_at)
content_entries(key, kind, version FK, data jsonb, deprecated, PK(key, kind, version))
                                                          -- producers keyed `<equipment>@<tier>`, config.toml as `config`

players(user_id PK FK, state jsonb, gold bigint CHECK ≥ 0, energy bigint CHECK ≥ 0,
        version bigint, created_at, updated_at)           -- state = the whole domain::PlayerState (D35)
player_rank(user_id PK FK, total_level, total_xp, reached_at)   -- projection, same tx; INDEX(total_level DESC, total_xp DESC, reached_at, user_id)

battles(id, user_id FK, biome, difficulty, monster, seed bigint, won, energy_spent, gold, xp, report jsonb, created_at)
                                                          -- report = whole BattleReport; INDEX(user_id, created_at DESC); purged after 7 d (D37)

market_listings(id, seller_id FK, item_key, instance jsonb NULL, qty_total, qty_remaining CHECK ≥ 0,
                unit_price CHECK > 0, status active|sold_out|cancelled|expired, created_at, expires_at,
                closed_at, escrow_returned)       -- the listing holds the escrow (D40)
market_trades(id, listing_id FK, buyer_id, seller_id, item_key, instance jsonb NULL, qty, unit_price,
              fee, proceeds, created_at, paid_out_at NULL,   -- seller is paid at their next request
              reversed_at NULL, reversed_by NULL)            -- operator reversal, once (D47)

friend_requests(id, from_id, to_id, created_at, UNIQUE(from_id, to_id), CHECK(from_id <> to_id))   -- pending only (D39); INDEX(to_id)
friendships(user_low, user_high, since, PK(user_low, user_high))   -- user_low < user_high; INDEX(user_high)
chat_messages(id bigint identity, user_id FK, body varchar(300), created_at, deleted_at)
                                                          -- INDEX(id DESC) WHERE live; kept 30 d unless under an open report
chat_mutes(user_id, muted_user_id, created_at, PK(user_id, muted_user_id), CHECK <>)   -- INDEX(muted_user_id)
chat_reports(id, message_id FK, reporter_id FK, reason spam|abuse|other, note varchar(300), status open|closed,
             created_at, closed_at, closed_by, resolution dismissed|message_deleted|sanctioned,
             UNIQUE(message_id, reporter_id))
ws_tickets(hash PK, user_id FK, session_id FK, expires_at)   -- single use, 30 s
user_sanctions(id, user_id FK, kind ban|mute|market_freeze, reason, until NULL = permanent, created_by,
               created_at, lifted_at, lifted_by, lift_reason)   -- D47; INDEX(user_id, kind) WHERE not lifted

audit_log(id, user_id, action, request_id, payload jsonb, created_at)   -- INDEX(user_id, created_at)
idempotency_keys(user_id, key uuid, request_hash, status, response jsonb, created_at, PK(user_id, key))
outbox(id, topic, payload jsonb, created_at, delivered_at)   -- topics `player.<uuid>`, `chat`, `mutes.<uuid>`; NOTIFY outbox <id> on insert
```

## 6. Transactions and concurrency

- Gameplay writes lock the player row with `SELECT … FOR UPDATE` and run the pipeline in `ARCHITECTURE.md §5` (`api::core::gameplay`). The player is created from the starting kit on first access. The idempotency check runs under the player lock, so retries of one key apply once.
- Cross-player operations lock rows **in a fixed order** to avoid deadlocks: friends writes lock both `users` rows by id ascending; the market never locks two players: a request locks its own player row, then listing rows (D40); sellers collect proceeds and returned escrow in their own next request.
- Second line of defence: `players.gold`/`energy` are copied out of the state with `CHECK ≥ 0`; item quantities are guarded by the engine's `Quantity` newtype and conservation tests (D35).
- Isolation is `READ COMMITTED` plus explicit locks. A lock wait ends after 4 s. Passing trouble (deadlock, lock timeout, full pool, lost connection) is rolled back and answered `503 unavailable` with `Retry-After`; the app repeats the request with the same `Idempotency-Key` (D63).
- Housekeeping (`db::housekeeping`, every 10 min) runs on one instance at a time (`pg_try_advisory_lock`). It deletes expired sessions, codes, tickets, nonces, idempotency keys (> 24 h) and routed outbox rows (> 1 d; never routed: > 3 d), and old battles, chat messages and audit rows (periods: SECURITY §4). It also marks listings past `expires_at` as `expired`; their escrow returns at the seller's next request.

## 7. Configuration (env)

```
DATABASE_URL, DATABASE_MAX_CONNECTIONS
BIND_ADDR=0.0.0.0:8080, METRICS_ADDR=127.0.0.1:9090
PUBLIC_BASE_URL, ASSET_BASE_URL               # prod: https://idlecrafter.rezflixtv.com (D54)
TRUSTED_PROXIES=<caddy ip/cidr>               # only these may set X-Forwarded-For
MAILER=log|smtp                               # smtp needs the SMTP_* values and MAIL_FROM (D51)
SMTP_HOST, SMTP_PORT=465, SMTP_TLS=implicit|starttls|none, SMTP_USER, SMTP_PASSWORD, MAIL_FROM
APPLE_CLIENT_ID, APPLE_TEAM_ID, APPLE_KEY_ID, APPLE_PRIVATE_KEY   # Sign in with Apple; all four or none (D59)
CONTENT_DIR=/app/content
IP_HASH_SECRET=<≥16 chars>                    # keys sessions.ip_hash (D34)
SERVE_ASSETS=false                            # true in dev, staging and prod: the API serves /assets/<hash>.png (D52)
REQUEST_TIMEOUT_SECS=15                       # whole request, including the player-lock wait
WS_PING_SECS=25, WS_BUFFER=256, WS_MAX_CONNECTIONS=5000   # per instance (D41)
WS_UPGRADES_PER_IP_PER_MIN=60                 # raise only for load tests from one address
RUST_LOG=info
```
Required: `DATABASE_URL`, `PUBLIC_BASE_URL`, `ASSET_BASE_URL`, `IP_HASH_SECRET`. Startup fails fast if a required variable is missing or invalid (with `MAILER=smtp`: `SMTP_HOST`, `SMTP_USER`, `SMTP_PASSWORD` and a `MAIL_FROM` mailbox; `SMTP_TLS` defaults to implicit on 465/2465 and STARTTLS otherwise, and `none` only works for a localhost relay). Secrets are `SecretString` and never logged. In debug builds `cargo run -p api` also reads `.env`. Throttle values live in `api::core::config::Limits` (SECURITY §2).

Commands: `cargo run -p api` (serve), `cargo run -p api -- openapi` (print the spec).

## 8. Testing

- **domain**: unit tests on a hand-built fixture (`src/test_fixture.rs`), proptest for the invariants (GAME_DESIGN §14), insta snapshots of battle logs (review changes with `cargo insta review`). Line coverage must stay ≥ 90 % (CI).
- **content**: valid fixtures pass; a broken fixture for every validation rule fails with the expected message.
- **db and api**: `#[sqlx::test]` gives each test a fresh database. Feature tests go through the HTTP router.
- **Concurrency**: parallel crafts on one station, 20 buyers racing for 10 units, parallel energy spends. Assert no double-spend.
- **Realtime**: `TestApp::serve()` runs the router on a loopback port; tests drive real sockets.
- **Load**: `tools/api-load` (HTTP at a fixed rate, percentiles per endpoint, exits 1 when the target is missed) and `tools/ws-load` (sockets and chat). Dev and staging only; how to run them: INFRA §9. Target: gameplay p95 under 100 ms at 200 req/s on 2 vCPU / 4 GB, and 1,000 WebSocket clients.

## 9. Performance results

2026-12-08, the release image and Postgres in a 2 vCPU / 4 GB VM, with 10,000 ranked players, 50,000 listings and 500,000 audit rows in the background:

| Run | Result |
|---|---|
| 200 req/s, 500 users, 60 s (target) | no errors, gameplay p95 **4.3 ms**, API ~8 % CPU |
| 800 req/s, 1,000 users, 30 s | no errors, gameplay p95 3.9 ms, 0.8 GB of 4 GB in use |
| 1,000 sockets chatting, 60 s | every message delivered, p95 40 ms, API 153 MB |

Known growth limit: `/leaderboard/me` counts the players ahead (about 1 ms per 10,000). Cache or approximate it past ~100,000 players. It reads `player_rank` alone, without joining `users`; keep it that way.
