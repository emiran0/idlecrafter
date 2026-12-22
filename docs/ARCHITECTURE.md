# Architecture

## 1. Principles

1. **Data-driven content, generic mechanics.** What exists in the game (categories, items, tools, monsters, biomes, quests, achievements, buffs) is TOML in `content/`. Code implements a small, fixed set of mechanic *kinds* (§4). New content = data + icon. New *kind* of mechanic = code.
2. **Pure domain core.** All rules live in `backend/crates/domain`, which has no IO, async, DB, clock or global RNG. Fully unit and property tested.
3. **Event-driven features.** Every state change emits domain events. Quests, achievements, stats, leaderboard, friend activity and (v2) push notifications subscribe. New features are added as new subscribers.
4. **Settle on read.** There's no per-user background ticking. Each request locks the player, computes elapsed progress deterministically, applies the action and persists, all in one transaction.
5. **Server authoritative.** The client renders server state and animates from server timestamps.
6. **Modular on both sides.** Each feature is one backend module and one iOS package. Features never call each other directly.
7. **Server-driven presentation.** The app builds category lists, item grids, quest lists and biome maps from `/v1/content`. New content needs no App Store update.
8. **Safe content evolution.** Content versions are hashed. In-flight jobs snapshot the parameters they started with. Removed content is deprecated, never deleted.

## 2. System overview

```
 iPhone app ──HTTPS/WSS──▶ Caddy (VPS) ──▶ api (Rust) ──▶ PostgreSQL
                             │                 │  ▲
                             └─ /assets/* ◀────┘  └─ LISTEN/NOTIFY (realtime fan-out)
                                (static icons, immutable cache)
 Home server (tailnet): staging stack, backups, monitoring
```

## 3. Repository layout

```
idlecrafter/                      # Cargo workspace root: members backend/crates/*, tools/*
├── CLAUDE.md
├── docs/
├── content/
│   ├── config.toml
│   ├── categories/  items/  equipment/  producers/  recipes/  upgrades/
│   ├── consumables/ combat/  quests/  achievements/  modifiers/
│   └── assets/{icons,scenes}/<key>.png
├── backend/
│   └── crates/
│       ├── domain/        # pure engine: state, settle, actions, battle sim, events
│       ├── content/       # TOML schemas, loader, validator, simulator CLI
│       ├── db/            # sqlx repositories + migrations
│       ├── auth/          # Argon2id, sessions, email codes
│       ├── api/           # axum app, middleware, OpenAPI, WS gateway
│       │   └── src/features/{auth,player,production,crafting,equipment,combat,
│       │                     consumables,quests,achievements,leaderboard,friends,
│       │                     market,chat}/
│       └── admin-cli/
├── ios/
│   ├── IdleCrafter.xcodeproj
│   └── Packages/{APIClient, Core, AssetCache, DesignSystem, Features/*}
├── openapi/openapi.json
├── tools/{gen-icons, gen-sounds, csv2toml, ws-load, api-load}
└── deploy/
```

### Crate dependency rules
```
api ─▶ auth, db, content, domain
db  ─▶ domain (types only)
content ─▶ domain (types only)
domain ─▶ (std, serde, rand_core, thiserror only)
admin-cli ─▶ api (library only: `api::admin`), db, domain   (D46)
```
`domain` must never depend on another workspace crate.

## 4. Mechanic kinds (code) and what content does with them

| Kind | Purpose |
|---|---|
| `Category` | Skill with an XP curve (Mining, Woodcutting, Farming, Fishing, Cooking, Alchemy, Combat, …) |
| `Item` | Stackable thing (ore, log, crop, fish, meal, quest material) |
| `Producer` | Passive generator: outputs with probabilities, optional inputs, storage cap, tick duration |
| `Converter` | Timed recipe on a station: inputs → outputs, duration, level requirement |
| `Equipment` | Instance item with slot, base stats, tier, upgrade path. Tools are equipment too |
| `Upgrade` | Cost and stat scaling per upgrade level |
| `Consumable` | Item with effects on use (meals restore energy, potions buff) |
| `Effect` | Shared effect language: `stat_mod`, `heal`, `damage_over_time`, `shield`, `stun`, `restore_energy` |
| `Monster` / `Biome` / `LootTable` | Combat content |
| `Quest` / `Objective` / `Reward` | Quest chains |
| `Achievement` | Tiered milestones over lifetime stats |
| `Modifier` | Buffs, nerfs and events with a target selector and time window |
| `LevelCurve` | XP → level |

## 5. Request pipeline (every gameplay write)

```
auth middleware → rate limit → idempotency check
→ BEGIN
→ SELECT player FOR UPDATE
→ domain::apply(state, rules, now, action)    # settle → subscribers → action → subscribers
     settle:      catch up producers, jobs, energy, buffs
     action:      checked first, run on a copy; a refusal leaves only the settle
     subscribers: quests, achievements, stats, rank
→ persist state (one jsonb row, D35) + projections + audit_log + outbox(events)
→ COMMIT
→ NOTIFY outbox <id>   # each instance routes it to its sockets (D41)
→ respond with fresh snapshot (or delta)
```

Reads (`GET /me/state`) call `domain::catch_up` (settle + subscribers) and persist the result, so progress is always written down. `rules` is the engine's `domain::Rules`, built once from content by `Content::rules()` (D25).

## 6. Events

- Defined as one enum in `domain::events` (e.g. `ItemProduced`, `ItemCrafted`, `ItemConsumed`, `EnergyChanged`, `EquipmentUpgraded`, `BattleWon`, `BattleLost`, `MonsterDefeated`, `LevelUp`, `TradeCompleted`, `QuestUnlocked`, `QuestReady`, `QuestCompleted`, `AchievementUnlocked`, `FriendRequestReceived`).
- Subscribers are pure functions `fn(&PlayerState, &Event, &Rules) -> Vec<Change>`. One applier turns changes into state and follow-up events (`StatChanged` → `AchievementUnlocked` → `XpGained` → `LevelUp` → `RankChanged`) in a bounded worklist (D28). They run inside the same transaction.
- Every change to gold or items is an event that carries the amount (`ItemProduced`, `ItemsConsumed`, `GoldSpent`, …), so `Ledger::of(events)` must equal the state diff (conservation, GAME_DESIGN §14).
- Events that need to leave the process (WS push, v2 push notifications) go through an `outbox` table plus `NOTIFY outbox <id>`, so they're delivered at least once. Chat messages and mute changes use the same pipeline; one listener per instance routes rows to its sockets (BACKEND §4, D41).

## 7. Time, randomness, determinism

- `now` comes from the request (`Clock` trait). Tests use a fake clock.
- Randomness is counter-based: tick *i* of a producer uses `ChaCha8Rng` seeded from `(slot_seed, i)`, and each battle has its own stored seed. `slot_seed`s and instance ids derive from the player's `seed` and an id counter in the state (D29). Replaying a seed reproduces the result, and settling in steps equals settling once.
- If tick counts ever get too large, switch to binomial sampling per aligned window of ticks. Record that as a decision first, because it changes the determinism guarantees.
- Offline progress is capped (`config.offline_cap_hours`).

## 8. Content versioning

- `content_version` is a hash of all content files.
- At startup the server upserts content into `content_entries` and records the version.
- Running converter jobs store a snapshot of their recipe (inputs, outputs, duration). Producers use the current rules from `last_settled_at` onward.
- Deprecated entries stay loadable: players keep the items and can sell them, but nothing new produces them.
