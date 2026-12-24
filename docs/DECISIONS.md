# Decisions

What was decided and why, in a line or two. How it works is in the topic docs; the full original texts are in git (`git show 8b1c408:docs/DECISIONS.md`).

- Add a row for every significant decision, **at most about 40 words**. Put the details in the topic doc.
- Never reuse or renumber a number: code comments cite them. To change a decision, add a new row and mark the old one "→ Dn".

| # | Date | Topic | Decision and why |
|---|---|---|---|
| D1 | 2026-12-04 | Platforms | v1 is iOS only; the API stays platform-neutral. Focus. |
| D2 | 2026-12-04 | Login | Register with email + password; log in with email **or** username. |
| D3 | 2026-12-04 | Sessions | Opaque, DB-backed: ~1 h access token, rotating 30-day refresh token with reuse detection. Revocable, unlike JWTs. |
| D4 | 2026-12-04 | Game rules | All balance and content is data in `content/*.toml`, so patches need no code changes. |
| D5 | 2026-12-04 | Content storage | TOML in git, validated in CI, loaded into memory, mirrored into the database. |
| D6 | 2026-12-04 | Old data | Fresh start: nothing from the old prototype's database was imported. |
| D7 | 2026-12-04 | Min iOS | iOS 26. No need to support older versions. |
| D8 | 2026-12-04 | Hosting | Self-hosted: prod on the netcup VPS behind the existing Caddy; staging, backups and monitoring at home on Proxmox; linked by Tailscale. |
| D9 | 2026-12-04 | First scope | Leaderboard and friends are in. Push, App Attest, admin panel, friend profiles and DMs came later on the list (see ROADMAP). |
| D10 | 2026-12-04 | Chat | 300 characters, rate limit, report, server-side personal mute. No word filter. Reports are handled with the admin CLI. |
| D11 | 2026-12-04 | Combat | A core category. Energy is its resource; biomes have difficulties, monsters have buffs and powers, gear is tradable and upgradable. |
| D12 | 2026-12-04 | Quests vs achievements | Quests are direct goals with real rewards. Achievements are lifetime milestones that only give XP. |
| D13 | 2026-12-04 | Icons | Served at content-hashed immutable URLs and cached on the device. Saves bandwidth, and new art needs no app release. |
| D14 | 2026-12-04 | Free Apple account | → D59. |
| D15 | 2026-12-04 | Quest materials | Untradable and can't be quick-sold, so quest progress stays meaningful. |
| D16 | 2026-12-04 | Combat loss | Costs only the energy spent. Low frustration. |
| D17 | 2026-12-04 | Combat mode | Single fights with an instant result. Idle hunts are possible later. |
| D18 | 2026-12-04 | Energy source | Energy comes from **eating cooked meals**; passive regen exists in config, default 0. Links crafting to combat. |
| D19 | 2026-12-04 | Achievement XP | Every achievement has a category and gives XP to it. |
| D20 | 2026-12-04 | Domain and email deferred | → D51 (email), D54 (domain). |
| D21 | 2026-12-04 | Docs structure | Hub `CLAUDE.md`, topic docs in `docs/`, small area `CLAUDE.md` files. |
| D22 | 2026-12-04 | Unverified accounts | Can play, but the market and chat need a verified email. Limits spam without slowing the start. |
| D23 | 2026-12-06 | Toolchain and CI | Exact Rust version in `rust-toolchain.toml`, bumped in its own PR. GitHub Actions pinned to commit SHAs, so a hijacked tag can't run. |
| D24 | 2026-12-06 | Legacy content | The old CSVs were converted once and are hand-maintained since. The converter was removed in D62. |
| D25 | 2026-12-06 | Engine rules type | `domain::Rules` is the engine's own pre-resolved view of the content, built by `Content::rules()`. Keeps `domain` free of TOML and `content`. |
| D26 | 2026-12-06 | Combat category | `combat.category` in config names the category that gets fight XP; the engine hard-codes no content key. |
| D27 | 2026-12-06 | Engine details | Open rules settled the simplest way that can't be exploited: re-enabling a tool never rolls early, buffs refresh instead of stacking, prepaid jobs aren't offline-capped, tier-ups happen in place. All in GAME_DESIGN §3–8. |
| D28 | 2026-12-06 | Subscribers | Pure functions from event to changes, applied by one bounded worklist, before and after the action (ARCHITECTURE §6). |
| D29 | 2026-12-06 | Ids and seeds | Derived from a seed and an id counter in the player's state, so a player can be replayed from the state alone. |
| D30 | 2026-12-06 | Craft quests and owned gear | → D31. |
| D31 | 2026-12-06 | Quest tree | Branching tree with **no accept step**: quests open by themselves, are tracked at once, and the reward is claimed. Progress is derived from lifetime stats, never stored, so quests can be patched without migrating players. |
| D32 | 2026-12-06 | Rate limiting | In-house, in memory (`auth::throttle`), on the injected clock. Move it to Postgres if there is ever more than one API instance. |
| D33 | 2026-12-06 | Validation | `auth` and `domain` newtypes, not a validator library. API tests drive the router in-process. |
| D34 | 2026-12-06 | Account details | A password change revokes all sessions. A deleted account keeps an anonymised row, so foreign keys stay valid. Argon2 runs behind a semaphore to bound memory. |
| D35 | 2026-12-06 | Player storage | `players.state` is the whole `PlayerState` as jsonb; whatever SQL needs to query gets a projection written in the same transaction. One read and one write per request. |
| D36 | 2026-12-06 | Gameplay API shape | Every gameplay call answers `{ state, events }`, without seeds. A refused write still saves the settle. Idempotency keys replay successes only. |
| D37 | 2026-12-06 | Fights | The **server** picks the seed, so nobody can retry until they win. The whole report is stored for 7 days for replays. |
| D38 | 2026-12-06 | Working with the docs | "Docs are a plan, not a cage": deviate from low-level directives when it helps, and record it. Golden rules never bend. |
| D39 | 2026-12-06 | Friends and leaderboard | Request rows exist only while pending; asking someone who already asked you accepts. The leaderboard uses competition ranking with keyset pages. |
| D40 | 2026-12-06 | Market money flow | The listing row holds the escrow; the buyer pays and receives at once; the seller collects at their next request. No request ever locks two players, so no deadlocks. |
| D41 | 2026-12-07 | Realtime | Every message is an `outbox` row announced with `NOTIFY`; one listener per instance routes it. Delivery is at least once, to open sockets only. A slow client is kicked, never waited for. |
| D42 | 2026-12-07 | iOS project setup | Hand-written Xcode project with synchronized folders, one Swift package per module, API client generated at build time. No XcodeGen or Tuist. |
| D43 | 2026-12-07 | iOS shared state | A `GameState` package holds the snapshot and every gameplay write; features never import each other. Strings are merged into the app's catalog by `sync-strings.py`. |
| D44 | 2026-12-07 | Server-computed values | The app never re-implements a game formula. If a screen needs a number, the API sends it. |
| D45 | 2026-12-07 | Live UI tests | Run against the real rules with a faster clock (`ui-backend.sh`). No test may depend on a timeout racing the network. CI half → D55. |
| D46 | 2026-12-08 | `admin-cli` uses the `api` library | Operator writes go through the same pipeline as player writes. No HTTP surface. |
| D47 | 2026-12-08 | Sanctions and operator writes | Ban, mute and market freeze, timed or permanent, lifted but never deleted. Every write needs a reason, is audited, and is a dry run unless `--yes`. Trade reversals are all or nothing. |
| D48 | 2026-12-08 | Load-test setup | The real image in a Colima VM sized like the VPS (INFRA §9). |
| D49 | 2026-12-08 | Live production on screen | Rolls are random, so the app syncs when production can have moved, only while Home or Skills is visible. Timing → D60. |
| D50 | 2026-12-08 | Level progress | Comes from the server (`level_xp`, `next_level_xp`), so a curve change needs no app release. |
| D51 | 2026-12-09 | Email provider | Resend over plain SMTP (`lettre`), free tier, from `rezflixtv.com` for now. Switching provider is configuration only. Mail is sent off the request path. |
| D52 | 2026-12-09 | Deploy | A `v*` tag builds, scans and publishes the image, deploys staging, then prod after approval. CI reaches the hosts over Tailscale with a key that can only run `deploy.sh`. Encrypted append-only backups at home. `/metrics` deferred. |
| D53 | 2026-12-09 | API image on Debian 13 | Security fixes reach it sooner than Debian 12, and the scan gate stays strict. |
| D54 | 2026-12-09 | Temporary domain | `idlecrafter.rezflixtv.com`, **DNS only** in Cloudflare: proxying would hide players' IPs from the rate limits. Server URLs are committed in the xcconfigs. |
| D55 | 2026-12-15 | iOS CI builds only | UI flows were slow and flaky on shared runners. Tests run locally before a PR. |
| D56 | 2026-12-22 | Workshop look | One fixed dark look with our own components and fonts, no Liquid Glass, `List` or SF Symbols. Standard behaviour stays underneath. |
| D57 | 2026-12-22 | Art as text | Pixel art is described in `art.toml` and rendered by `gen-icons`; hand-drawn PNGs win. Scenes are content too, so a new biome needs no app release. |
| D58 | 2026-12-22 | Sound and haptics | Short synthesised effects for real events, on by default, respecting the silent switch. No background music. |
| D59 | 2026-12-22 | Sign in with Apple | Paid Apple account. The server checks Apple's token itself and connects accounts by an email **both** sides verified. Deletion revokes access at Apple; no Apple tokens are stored. |
| D60 | 2026-12-22 | Timers | Countdowns run on the device from server times (producers show none → D65). Production on screen syncs about every 5 s, and automatic syncs are at least 2 s apart. |
| D61 | 2026-12-23 | Action history | `audit_log` is kept 12 months, also after an account is deleted. The privacy policy must state the same periods (SECURITY §4). |
| D62 | 2026-12-24 | Leaner docs before v1 | Removed the legacy doc and its converter, the game brief template and the first-time server setup; shortened this log. Room for the v1 game design, which is worked out with the owner and then written down. |
| D63 | 2026-12-24 | Passing database trouble is a 503 | A full pool, a lost connection, a lock timeout or a deadlock answers `503 unavailable`, which every app version already repeats by itself; `500` is left for bugs. Lock waits end after 4 s, so one stuck request can't block the pool. |
| D64 | 2026-12-24 | Only combat gear is for sale | Tools and stations are `untradable`, checked by the content validator. Listings from before can't be bought; the item goes back on cancel or expiry. |
| D65 | 2026-12-24 | Producers without timers | Future producers differ in period and outputs, so a "next roll" countdown and a sound per item don't scale. A working tool moves, says "Working" (or what it waits for), and "+n" rises silently when items arrive. |
| D66 | 2026-12-24 | Skill pages | Two tabs, Work and Items. Producers of a kind share one row and one lever; a tap opens each piece. Outputs and chances are behind an info button. |
| D67 | 2026-12-24 | Producer inputs | Inputs belong to the producer and are used by every roll, found something or not, so their use is steady. Producers may roll at different speeds: cards show it as a picture (−1 oil → 5s → +2), not as sentences, and an arrow at the stock tells whether all running producers fill or drain it. |
