# Decisions

Add a new row for every significant decision. Don't silently change an existing one: add a new row that supersedes it.

| # | Date | Topic | Decision | Why |
|---|---|---|---|---|
| D1 | 2026-12-04 | Platforms | v1 is iOS only. The API stays platform-neutral. | Focus. Android and web come after v1 progress. |
| D2 | 2026-12-04 | Login | Register with email + password. Log in with email **or** username + password. | Simple and familiar. |
| D3 | 2026-12-04 | Sessions | Opaque DB-backed sessions: access token about 1 h, rotating 30-day refresh token with reuse detection. | Revocable and simple. Every request already touches the DB. Clients treat tokens as opaque, so a later JWT switch only changes the server. |
| D4 | 2026-12-04 | Game rules | All balance and content is data in `content/*.toml`. | Patches, buffs and nerfs without code changes. Reviewable diffs. |
| D5 | 2026-12-04 | Content storage | TOML in git, validated in CI, loaded into memory, mirrored into DB tables. | Version history, review, validation, reproducible environments. |
| D6 | 2026-12-04 | Data migration | Fresh start. Only the old CSV game content is converted. | Old data has float gold and broken timestamps. |
| D7 | 2026-12-04 | Min iOS | iOS 26. Re-check the newest major at project start. | No need to support 17/18. Gets the latest SwiftUI and Liquid Glass. |
| D8 | 2026-12-04 | Hosting | Self-hosted. Prod on the netcup VPS (2 vCPU, 4 GB, 100 GB) behind the existing Caddy. Staging, backups and monitoring on the home Proxmox (Docker LXC + Portainer). Linked by Tailscale. | Owner's infrastructure. |
| D9 | 2026-12-04 | v1 scope | v1 includes the leaderboard and friends (requests + list). Push notifications, App Attest, admin panel, friend profiles and DMs are v2. | Scope control. |
| D10 | 2026-12-04 | Chat | 300-char limit, rate limit, report, personal mute stored on the server. No word filter. Reports handled with the admin CLI. | Minimum safe chat. |
| D11 | 2026-12-04 | Combat | Combat is a core v1 category. Energy is the combat resource. Biomes with difficulty levels, monsters with buffs and powers, tradable and upgradable weapons, armour and tools. | Owner's core design. |
| D12 | 2026-12-04 | Quests vs achievements | Quests are direct goals with real rewards, from tutorial to long-term. Achievements are lifetime milestones with an XP-only reward. | Different purposes. |
| D13 | 2026-12-04 | Icons | Server-delivered, content-hashed immutable URLs, cached on device. Generated pixel-art placeholders in v1. | Saves bandwidth and CPU on both sides. Owner's art comes later. |
| D14 | 2026-12-04 | Apple account | Free account: simulator and own-device builds only. Email codes instead of universal links. | No paid program yet. |
| D15 | 2026-12-04 | Quest materials | Untradable, and they can't be quick-sold. | Keeps quest progression meaningful. |
| D16 | 2026-12-04 | Combat loss | Losing costs only the energy spent. No item, gold or durability loss. | Low frustration. The value is tunable in config. |
| D17 | 2026-12-04 | Combat mode | Single fights only in v1 (spend energy, get the result instantly). Idle hunts are possible later. | Simpler first version. |
| D18 | 2026-12-04 | Energy source | Energy comes back by **eating cooked meals** (the Cooking category). Passive regen exists as a config value, default `0` (off). | Links the crafting economy to combat. |
| D19 | 2026-12-04 | Achievement XP | Every achievement has a category and grants XP to that category. | Default choice, since the owner hasn't decided. Change if needed. |
| D20 | 2026-12-04 | Domain & email | Deferred. Built behind env vars: `PUBLIC_BASE_URL`, `ASSET_BASE_URL`, `MAILER=log`/`smtp`. | Owner decides later. Nothing is blocked. |
| D21 | 2026-12-04 | Docs structure | A hub `CLAUDE.md`, topic docs in `docs/`, and small area `CLAUDE.md` files in `backend/`, `ios/` and `content/`. | Focused context for AI-assisted coding. |
| D22 | 2026-12-04 | Unverified accounts | Players can play before verifying their email, but the market and chat need a verified email. | Limits spam and abuse without slowing onboarding. Owner should confirm. |
| D23 | 2026-12-06 | Toolchain & CI | Rust pinned to an exact stable release in `rust-toolchain.toml` (1.100.1, edition 2024), bumped in its own PR. Local Postgres is `deploy/compose.local.yml`, included by the root `docker-compose.yml`. GitHub Actions are pinned to commit SHAs (tag in a comment); cargo tools come from `taiki-e/install-action` so they run on the pinned toolchain. | Same compiler everywhere. One compose definition per environment, all in `deploy/`. SHA pins stop a moved or hijacked tag from running in CI. |
| D24 | 2026-12-06 | Legacy content | `tools/csv2toml` converts the legacy CSVs once (a bootstrap; converted files are hand-maintained afterwards). Legacy item names are fixed: mined → `_ore`, smelted → `_bar`. Oil Silo, Oil Factory, Excavator and the `Crafting` category are dropped; Fishing Rod, Mortar and Titanium get the recipes and outputs they never had. The six CSVs are committed under `tools/csv2toml/legacy/`. | The old names were inverted and contradicted CONTENT.md. Dropped entries had no rules to convert. Committed inputs keep the conversion reproducible and tested. |
