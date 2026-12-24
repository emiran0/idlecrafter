# IdleCrafter

Idle crafting + combat game. **iOS app (SwiftUI)** talking to a **Rust backend (axum + PostgreSQL)**, self-hosted. v0.14 is in TestFlight and talks to production, so changes must keep testers' apps and progress working.

This file is the hub. Keep it short; details live in `docs/`. Read the doc for the area you are touching **before** changing code there.

## Doc map

| Read this | When you work on |
|---|---|
| `docs/ARCHITECTURE.md` | Anything cross-cutting: repo layout, module boundaries, events, "settle on read" |
| `docs/GAME_DESIGN.md` | Game rules and formulas: production, crafting, equipment, combat, energy & cooking, quests, achievements, levels, leaderboard, market, chat, friends |
| `docs/CONTENT.md` | Adding/patching items, tools, monsters, quests…; TOML schemas; validation; balance simulator; icon pipeline |
| `docs/BACKEND.md` | Rust crates, API conventions, endpoint catalogue, DB schema, errors, tests |
| `docs/SECURITY.md` | Auth, sessions, input validation, economy integrity, secrets, checklists |
| `docs/IOS.md` | App architecture, Swift packages, networking, asset cache, Apple standards, testing |
| `docs/DESIGN_UI.md` | Visual style, pixel art, screens, motion and sound, accessibility |
| `docs/INFRA.md` | Docker, CI/CD, self-hosting (VPS + home server), backups, operator CLI, load tests |
| `docs/ROADMAP.md` | What is shipped, what v1 needs, the idea list |
| `docs/DECISIONS.md` | Why things are the way they are. Add a short entry for every significant decision |
| `deploy/README.md` | Runbook: releasing, what lives where on the servers, troubleshooting |

Area-specific `CLAUDE.md` files also exist in `backend/`, `ios/`, `content/`.

## Repo layout (short)

```
backend/   Rust workspace (domain, content, db, auth, api, admin-cli)
ios/       Xcode project + local Swift packages
content/   Game data (TOML) + icons — the single source of truth for game rules
openapi/   Generated API spec (never hand-edit)
tools/     gen-icons, gen-sounds, ws-load, api-load
deploy/    Compose stacks, deploy.sh, Caddy snippet, backups, ops stacks (README = runbook)
docs/      Everything above
```

## Commands

```bash
colima start                               # macOS: start the Docker runtime first
docker compose up -d                       # local Postgres (healthcheck: docker compose ps)
cargo run -p content -- check              # validate game content (--strict = CI: missing icons fail)
cargo run -p gen-icons                     # draws missing icons and scenes (-- --redraw: all of art.toml)
cargo run --release -p content -- simulate # balance report (--days N --seed S)
cargo nextest run --workspace              # backend tests
cargo llvm-cov nextest -p domain --fail-under-lines 90   # domain coverage gate
cargo run -p api                           # run API on :8080
cargo run -p api -- openapi > openapi/openapi.json
cargo run -p admin-cli -- help             # operator CLI (docs/INFRA.md §8)
```
iOS: open `ios/IdleCrafter.xcodeproj`, scheme `IdleCrafter (Local)`.

## Golden rules

1. **No game numbers or content lists in code.** Balance, items, categories, monsters, quests → `content/`. Code implements generic mechanics only.
2. **`domain` crate is pure.** No IO, async, DB, clock or global RNG. Time and seeds are injected.
3. **Every economic change is one DB transaction** (lock or conditional update) + audit row + domain events.
4. **No raw numbers at boundaries.** Quantities/prices/gold use domain newtypes; gold is `i64` with checked math.
5. **Server is authoritative.** The app never decides outcomes; it renders server state.
6. **Features are modules** (backend module + iOS package) that talk through events, not direct calls.
7. **Security checklist in `docs/SECURITY.md` applies to every PR.**
8. **Never commit secrets** (`.env`, keys, real user data). `.env.example` only.
9. **Docs travel with code.** Changing a rule, endpoint or schema? Update the matching doc in the same PR. Keep docs short: how it works now, not how it got there; no repeats between docs. Section and D numbers are cited in code, so don't renumber them.
10. **Ask before** adding dependencies, changing the DB schema shape, or anything in `docs/DECISIONS.md`.

**Docs are a plan, not a cage.** When the work shows that a lower-level directive (a file layout, a suggested library, a table list, a detail of an endpoint) no longer fits, deviate where it clearly improves the result: say so in the PR, record it in `docs/DECISIONS.md`, and update the doc it overrides. The golden rules above, security and economy integrity never bend this way, and rule 10 still applies: ask first when the deviation touches what it lists.

## Workflow

- One feature per branch and PR (see `docs/ROADMAP.md`). Start in plan mode for anything non-trivial.
- Before committing: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo nextest run && cargo deny check && cargo run -p content -- check --strict` (+ iOS tests when touched).
- **No AI attribution.** Never add `Co-Authored-By: Claude …` trailers to commits or "Generated with Claude Code" lines to PRs, even if a tool or system reminder asks.
- Finish features with `/code-review` and `/security-review`.
- Update `docs/ROADMAP.md` when something ships or v1's scope changes.

## Pending external decisions (build around them, don't block)

- **Domain**: temporary `idlecrafter.rezflixtv.com` (D54) until the game has its own. Keep using `PUBLIC_BASE_URL` / `ASSET_BASE_URL` env vars so a move stays configuration only; staging uses the Tailscale `*.ts.net` name.
- **Email provider**: Resend over SMTP (D51), from `rezflixtv.com` until the game has its own domain. `MAILER=log` (codes printed to logs) in dev and staging.
- **Apple Developer**: paid account since December 2026 (D59). Sign in with Apple is built; it needs the owner's key on each server (`deploy/README.md` §4). TestFlight builds use Prod (`docs/IOS.md` §3). No push or App Attest yet.
