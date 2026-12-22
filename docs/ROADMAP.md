# Roadmap

Each phase is one branch and PR (split bigger phases into several PRs). For every phase, start Claude Code with:

> Read `CLAUDE.md` and the docs listed for this phase. Plan Phase N in plan mode, then implement it until every "Done when" item passes.

Tick boxes as items land.

---

## Phase 0: Foundation
Docs: ARCHITECTURE, BACKEND §1–2, INFRA §2–4
- [x] Monorepo layout, `.gitignore`, `.editorconfig`, `.env.example`, root `docker-compose.yml` (Postgres 17 + healthcheck)
- [x] Cargo workspace at repo root (members `backend/crates/*`, `tools/*`) with empty crates, `rust-toolchain.toml`, `clippy.toml`, `rustfmt.toml`, `deny.toml`
- [x] GitHub Actions skeletons (backend-ci, content-ci, ios-ci stub, security)
- [x] Claude Code project settings: hooks to run `cargo fmt` on edited `.rs` files and block writes to `.env*`; allowlist for common read-only commands (kept local in `.claude/`, gitignored)
- **Done when:** CI is green on the empty workspace and `docker compose up -d` gives a healthy DB.

## Phase 1: Content system + icons
Docs: CONTENT, GAME_DESIGN, DESIGN_UI §3
- [x] `content` crate: schemas for every kind in CONTENT §3, loader, validator, `content_version`, icon manifest
- [x] `tools/csv2toml`: converts the old CSVs (see LEGACY) into `content/`
- [x] New content: Cooking category, stove station, about 8 meals. Combat: 2 biomes × 3 difficulties, about 10 monsters, starter weapons and armour, loot tables. Main quests 001–015 (tutorial). About 10 achievements
- [x] `tools/gen-icons` + generated placeholder icons + `_preview.png`
- **Done when:** `content check` passes on real content, and each broken fixture fails with a clear message.

## Phase 2: Domain engine + simulator
Docs: ARCHITECTURE §5–8, GAME_DESIGN
- [x] Newtypes, `PlayerState`, `settle` (producers, converters, energy, effects expiry), modifiers
- [x] Actions: craft, queue/cancel, enable/disable, equip/upgrade, use consumable, sell, fight (battle sim), quest claim (quest tree, D31)
- [x] Events and subscribers: quests, achievements, stats, rank
- [x] `content simulate` with a greedy bot and a report
- **Done when:** the property tests in GAME_DESIGN §14 pass, battle log snapshots are stable, and `domain` has at least 90 % line coverage.

## Phase 3: Database + auth
Docs: BACKEND §5–7, SECURITY §2
- [x] Migrations, content mirroring at startup, `Config` from env
- [x] Register, login (email or username), refresh rotation and reuse detection, logout and logout-all, verification and reset codes, change password, delete account
- [x] Rate limits, problem+json errors, `MAILER=log`
- **Done when:** the integration tests in SECURITY §2 pass (duplicates, wrong password, rotation and reuse, logout, code expiry and attempts, throttling).

## Phase 4: Core gameplay API
Docs: BACKEND §3–4, §6
- [x] `/me`, `/me/state`, `/content` (ETag), and icon static dir in dev
- [x] Equipment craft, enable and disable, stations and jobs, inventory sell, use consumable, equip and upgrade
- [x] Idempotency keys, audit log, outbox
- [x] OpenAPI export and CI diff check
- **Done when:** the LEGACY parity items for gameplay pass as API tests, and concurrency tests never double-spend.

## Phase 5: Combat
- [x] Biomes endpoint (unlock state), fights endpoint, loot, XP, battle retention job
- **Done when:** fights are deterministic for a given seed, energy never goes negative under parallel fights, and a "cook → eat → fight" API test passes.

## Phase 6: Quests, achievements, leaderboard, friends
- [x] Quests endpoints, achievements endpoint, leaderboard (+ my rank), friends and requests
- **Done when:** the tutorial quests can be claimed end to end in an API test, leaderboard tie-break tests pass, and friend edge cases (self, duplicate, reverse-pending → auto-accept, limits) are covered.

## Phase 7: Market
- [x] Stackable and instance listings, escrow, buy, cancel, expiry, fees, history. Untradable items blocked
- **Done when:** conservation property tests pass, and with 20 parallel buyers against a 10-unit listing exactly 10 sell.

## Phase 8: Realtime
- [x] WS ticket and gateway, heartbeat, bounded buffers, LISTEN/NOTIFY fan-out, chat (300 chars, rate limit), mutes, reports, player events
- **Done when:** 1k simulated sockets stay within budget in a 4 GB container, a slow client can't stall others, and muted users are invisible to the user who muted them.

## Phase 9: iOS foundation
Docs: IOS, DESIGN_UI
- [x] Xcode project (iOS 26, Swift 6), packages, xcconfigs, generated `APIClient` + middlewares
- [x] `Core` (AuthStore and Keychain), `AssetCache`, `GameContent`, `Realtime`, `DesignSystem`
- [x] Auth screens (login with email or username, register, verify code, forgot and reset)
- **Done when:** register and login work on the simulator and on your own iPhone (free provisioning), tokens are only in Keychain, and AssetCache tests pass.

## Phase 10: iOS features
- [x] Home, Skills (producers, stations), Inventory, Equipment, Combat (+ battle replay), Quests (+ TipKit tutorial), Achievements, Leaderboard, Friends, Market (+ Swift Charts), Chat (mute, report), Profile (password, delete, logout-all), Encyclopaedia
- [x] Accessibility pass, String Catalog, dark mode, privacy manifest
- [x] Checked on a physical iPhone (free provisioning), 2026-12-08: iPhone 16 Pro against the local API over the LAN. Register and verify, gameplay screens, friends, market (partial buy, sold out, payout), chat, live updates over the socket, and the Phase 11 mute and ban (refusal, sign-out, `account_suspended`, unban) all behaved as specified
- [x] Timers keep running after 0:00, production on screen every 5 s (2026-12-22, D60)
- [x] Device-check follow-up (2026-12-08): live production on Home and Skills (D49), level progress from the server (D50), typed quantities, chat copy/add-friend and keyboard, recipe sheet, skill items, market shortcut, stale leaderboard and friends notice, repeating tutorial tip
- **Done when:** every LEGACY parity item and every new system works on device, and the UI test flows in IOS §9 pass (locally since D55).

## Phase 11: Hardening
- [x] Full `/security-review`, threat model update, load test on VPS-sized limits, index tuning (SECURITY §7, BACKEND §9)
- [x] `admin-cli`: reports, sanctions, trade reversal, grants, session revoke, `mail test` (INFRA §8, D46, D47)
- [x] Action history deleted after 12 months (2026-12-23, D61)
- [x] `backend/Dockerfile` brought forward from Phase 12 for the load test (D48)
- **Done when:** no high or critical findings are open and the performance targets in BACKEND §8 are met.

## Phase 12: Self-hosted deploy
Docs: INFRA
- [x] Staging stack on Proxmox (Tailscale HTTPS), release workflow, backups and a restore drill, monitoring and alerts (2026-12-09: `v0.12.1` deployed staging by itself; first restore drill OK, `deploy/backup/RESTORE_LOG.md`; Uptime Kuma alerts deferred by the owner, Dozzle and Beszel in place)
- [x] Prod stack on the VPS, ready to switch on once the domain is set (D20); email is ready (Resend over SMTP, D51) (2026-12-09: `v0.12.1` deployed after approval, nightly backup running; public at `idlecrafter.rezflixtv.com`, D54)
- [x] Repo side (D52): staging and prod compose stacks, `deploy.sh` (forced command, health check, automatic rollback), `release` workflow (image scan, GHCR, staging, approved prod), backups (append-only restic) and restore drill, Uptime Kuma/Beszel/Dozzle wiring, setup runbook (`deploy/README.md`)
- **Done when:** a tag deploys to staging automatically, prod deploys on approval, and the restore drill succeeds.

## Phase 13: Look and feel
Docs: DESIGN_UI, CONTENT §7
- [x] Workshop art direction: own components, fonts, tab bar and headers on every screen (D56)
- [x] Redrawn pixel art: icons, a scene per skill and biome, UI glyphs, app icon (D57)
- [x] Motion, sound effects and haptics on real events, with switches in Profile (D58)
- **Done when:** every screen is in the Workshop look, and it works on iPad, at the largest text size and with Reduce Motion.

## Phase 14: Sign in with Apple
Docs: SECURITY §2, INFRA §7
- [x] Server: token checks, connect by verified email, accounts without a password, revocation on deletion (D59)
- [x] App: Apple's button, "Choose your name", deletion confirmed with Apple
- [ ] Owner: capability, key and mail sender at Apple, values on staging and prod (runbook 6.7)
- **Done when:** a player signs in with Apple on a real iPhone against prod, returns, and deletes the account.

---

## v2 backlog
- Push notifications (craft finished, friend request), Live Activities and widgets
- App Attest anti-cheat, App Store release (TestFlight builds started with 0.14.0; needs the privacy policy page and its `PRIVACY_POLICY_URL`, and the game's own domain first)
- Admin web panel, chat word filter, global moderation tools UI
- Friend profiles, DMs, friend activity feed, gifting
- Idle "hunts" (auto-repeat fights), dungeons and bosses, more biomes
- Per-category and seasonal leaderboards
- Android or web client (API is ready; add CORS and cookie auth for web)
