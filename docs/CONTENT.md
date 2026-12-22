# Content (game data)

`content/` holds **every game rule and definition**. Player data lives in Postgres. Code reads content through typed structs in `backend/crates/content`. The examples below define the schema, and the Rust structs must match them. If you change a schema, update this doc in the same PR.

## 1. Layout

```
content/
├── config.toml                 # global constants (starting kit, energy, market, combat, caps)
├── categories/*.toml           # one file per category (XP curve, display, icon, scene)
├── items/<category>.toml       # stackable items
├── equipment/<group>.toml      # tools, stations, weapons, armour (instances)
├── producers/<category>.toml   # passive production per tool/tier
├── recipes/<station>.toml      # converter recipes
├── upgrades/*.toml             # upgrade cost/scaling tables
├── consumables/*.toml          # meals, potions (effects)
├── combat/{biomes,monsters,loot}.toml
├── quests/{main,<category>}.toml
├── achievements/*.toml
├── modifiers/*.toml            # buffs/nerfs/events
└── assets/
    ├── art.toml                # the pixel art as text; gen-icons renders it (DESIGN_UI §3)
    ├── icons/<key>.png         # 32×32 pixel art, filename = icon key
    └── scenes/<key>.png        # 96×48 backdrops, filename = scene key
```

## 2. Keys and conventions

- Keys look like `<category>.<name>`, lowercase snake: `mining.copper_ore`, `cooking.fish_stew`. **Never rename a shipped key.** Deprecate it and add a new one.
- Every entry has `name`, `description` and `icon` (defaults to its key). It can also have `deprecated = true`.
- Durations are in seconds, chances are 0.0–1.0, gold is an integer.
- Tables are kept small and explicit. Use comments to say *why* a number is what it is.

## 3. Schema examples

```toml
# config.toml
offline_cap_hours = 12
equipment_slots = ["weapon", "head", "chest", "legs", "feet", "hands", "trinket"]
stats = ["hp", "attack", "defence", "speed", "crit_chance", "crit_mult"]   # player + monster stats

[energy]
max = 100
regen_per_minute = 0          # D18: energy comes from meals; 0 = no passive regen

[market]
fee_pct = 5
listing_hours = 72
quick_sell_mult = 1.0
max_unit_price = 1_000_000_000

[combat]
max_turns = 50
defence_factor = 0.5
damage_roll = [0.9, 1.1]        # attack × uniform roll in this range
category = "combat"             # D26: gets fight XP; its level is the combat level

[combat.player]                 # player stats = base + per_level × combat level (+ gear, buffs)
base = { hp = 50, attack = 5, defence = 2, speed = 3, crit_chance = 0.05, crit_mult = 1.5 }
per_level = { hp = 5, attack = 1, defence = 0.5 }

[friends]
max = 100
max_pending = 20

[chat]
max_len = 300                 # ≤ 300 (the database column)
max_mutes = 500
history_page_max = 100

[starting_kit]
gold = 10
energy = 50
items = { "mining.stone" = 10 }
equipment = ["core.player_hands"]
```

```toml
# categories/mining.toml
[category]
key = "mining"
name = "Mining"
icon = "category.mining"
scene = "scene.mine"          # optional backdrop (assets/scenes/)
ambience = "dust"             # optional effect over it
level_curve = { kind = "table", xp = [0, 5000, 12000, 25000, 50000, 90000, 150000, 240000, 370000, 550000] }
```

```toml
# items/mining.toml
[[item]]
key = "mining.copper_ore"
name = "Copper Ore"
category = "mining"
gold_value = 4
xp = 4
tags = ["ore"]                # used by achievements/quests ("produced_tag:ore")

[[item]]
key = "quest.ancient_whetstone"
name = "Ancient Whetstone"
category = "mining"
gold_value = 0
untradable = true             # D15: quest materials can't be traded or quick-sold
tags = ["quest_material"]
```

```toml
# equipment/tools.toml
[[equipment]]
key = "mining.pickaxe"
name = "Pickaxe"
kind = "tool"                 # tool | station | weapon | armour
category = "mining"
max_instances = 1
tiers = [
  { tier = 1, level_req = 1, craft = { inputs = { "mining.stone" = 10 }, seconds = 1 } },
  { tier = 2, level_req = 3, craft = { inputs = { "mining.iron_bar" = 800 }, seconds = 1 } },
]
upgrade_table = "tools.standard"

# equipment/weapons.toml
[[equipment]]
key = "combat.iron_sword"
name = "Iron Sword"
kind = "weapon"
slot = "weapon"
category = "combat"
tiers = [ { tier = 1, level_req = 2, stats = { attack = 8, speed = 1 },
            craft = { inputs = { "mining.iron_bar" = 20, "woodcutting.oak_log" = 5 }, seconds = 60 } } ]
upgrade_table = "weapons.standard"
```

```toml
# producers/mining.toml
[[producer]]
equipment = "mining.pickaxe"
tier = 1
tick_seconds = 5
storage_cap = 5000            # per output item, optional
outputs = [
  { item = "mining.stone",      chance = 0.50, qty = 1 },
  { item = "mining.copper_ore", chance = 0.25, qty = 1 },
]

[[producer]]
equipment = "mining.oil_factory"
tier = 1
tick_seconds = 10
outputs = [ { item = "mining.fuel", chance = 1.0, qty = 1, inputs = { "mining.crude_oil" = 2 } } ]
```

```toml
# recipes/stove.toml
[[recipe]]
key = "cooking.fish_stew"
station = "cooking.stove"
min_station_tier = 1
level_req = { cooking = 2 }
inputs = { "fishing.trout" = 2, "farming.potato" = 1 }
outputs = { "cooking.fish_stew" = 1 }
seconds = 30
```

```toml
# consumables/meals.toml
[[consumable]]
item = "cooking.fish_stew"
effects = [
  { kind = "restore_energy", amount = 15 },
  { kind = "stat_mod", stat = "attack", op = "mul", value = 1.05, duration_seconds = 1800 },
]
```

```toml
# upgrades/standard.toml
[[upgrade_table]]
key = "weapons.standard"
max_level = 10
cost = { gold = { base = 50, growth = 1.6 }, materials = [ { item = "mining.iron_bar", base = 5, growth = 1.4 } ] }
stat_growth_pct_per_level = 8
special = { 5 = { "quest.ancient_whetstone" = 1 }, 10 = { "quest.ancient_whetstone" = 3 } }
```

```toml
# combat/monsters.toml
[[monster]]
key = "forest.wolf"
name = "Grey Wolf"
level = 3
stats = { hp = 40, attack = 7, defence = 2, speed = 3, crit_chance = 0.05, crit_mult = 1.5 }
buffs = [ { stat = "speed", op = "add", value = 1 } ]
powers = [ { trigger = { every_n_turns = 3 }, effect = { kind = "damage_over_time", per_turn = 3, turns = 2 } } ]
xp = 12
loot = "forest.wolf"

# combat/biomes.toml
[[biome]]
key = "forest"
name = "Whispering Forest"
unlock = { level = { combat = 1 } }
difficulties = [
  { key = "normal", energy = 5,  stat_mult = 1.0, loot_mult = 1.0, xp_mult = 1.0 },
  { key = "hard",   energy = 8,  stat_mult = 1.6, loot_mult = 1.5, xp_mult = 1.8, unlock = { level = { combat = 5 } } },
  { key = "elite",  energy = 12, stat_mult = 2.5, loot_mult = 2.2, xp_mult = 3.0, unlock = { quest = "main.040_forest_warden" } },
]
monsters = [ { monster = "forest.wolf", weight = 60 }, { monster = "forest.boar", weight = 40 } ]

# combat/loot.toml
[[loot_table]]
key = "forest.wolf"
gold = { min = 2, max = 6 }
drops = [ { item = "combat.wolf_meat", chance = 0.6, qty = [1, 2] },
          { item = "combat.wolf_pelt", chance = 0.3, qty = [1, 1] } ]
```

```toml
# quests/tutorial.toml — a tree, no accept step (D31)
[[quest_group]]
key = "tutorial"
name = "Tutorial"
description = "Learn the loop."
order = 1                       # app sort order

[[quest]]
key = "main.001_a_real_tool"
group = "tutorial"
title = "A Real Tool"
text = "Turn your 10 stones into a pickaxe."
objectives = [{ kind = "craft_items", item = "mining.pickaxe", qty = 1 }]   # no `unlock`: open from the start
rewards = { gold = 10, xp = { mining = 50 } }

[[quest]]
key = "guide.020_deep_vein"
group = "guide"
title = "The Deep Vein"
unlock = { quests = ["guide.019_iron_will"], any_of = ["mining.a", "mining.b"], level = { mining = 8 } }
objectives = [
  { kind = "produce_items", item = "woodcutting.oak_log", qty = 100_000 },
  { kind = "deliver_items", items = { "mining.iron_bar" = 500 } },          # taken when claimed
]
count = "since_unlock"          # default "lifetime"
rewards = { gold = 250_000, items = { "quest.ancient_whetstone" = 2 }, xp = { woodcutting = 50_000 } }
```

```toml
# achievements/mining.toml
[[achievement]]
key = "mining.ore_hoarder"
name = "Ore Hoarder"
category = "mining"            # D19: XP goes to this category
stat = "produced_tag:ore"
tiers = [ { at = 1_000, xp = 500 }, { at = 10_000, xp = 3_000 },
          { at = 100_000, xp = 20_000 }, { at = 1_000_000, xp = 150_000 } ]
```

```toml
# modifiers/2027-01-winter-event.toml
[[modifier]]
key = "event.winter_mining_rush"
target = "category:mining"     # global | category:<key> | equipment:<key> | item:<key> | biome:<key>
stat = "production_chance"     # production_chance | tick_speed | craft_speed | xp_gain | loot_mult | energy_cost
op = "mul"
value = 1.25
from = 2027-01-10T00:00:00Z
until = 2027-01-17T00:00:00Z
```

### 3.1 Field reference (beyond the examples)

The Rust structs in `backend/crates/content/src/schema.rs` are the exact schema; every struct rejects unknown fields.

| Where | Field | Notes |
|---|---|---|
| every entry with an icon | `description` (default `""`), `icon` (default = key), `deprecated` | Icons: categories, items, equipment, monsters, biomes, achievements |
| `categories/` | `level_curve` | `{ kind = "table", xp = [0, …] }` (starts at 0, strictly increasing) or `{ kind = "geometric", first, ratio, max_level }` (level 2 needs `first`, ×`ratio` per level) |
| `categories/`, biomes | `scene`, `ambience` | Both optional (D57). `scene` is the key of a 96×48 image in `assets/scenes/`; without one the app shows its own workshop scene. `ambience` is one of `embers`, `leaves`, `bubbles`, `dust`, `steam` |
| `items/` | `xp`, `tags`, `untradable` | Tags are snake_case. Special tags: `quest_material` (must be untradable, gold 0), `meal` (needs a `restore_energy` consumable). Other tags pick the placeholder icon (`ore`, `bar`, `gem`, `rock`, `log`, `tree`, `seed`, `crop`, `fish`, `meal`, `potion`, `fuel`, `meat`, `pelt`) |
| `equipment/` | `category` | Required, except for `core.*` |
| | `slot` | Weapons and armour only, from `config.equipment_slots` |
| | `max_instances` (default 1), `untradable` | |
| | `tiers[].level_req` (default 1), `craft = { inputs, gold?, seconds }` (absent = not craftable), `stats`, `queue_slots` | Tiers are listed 1, 2, 3…; `queue_slots` is required on stations and only allowed there |
| `producers/` | `outputs[].inputs` | Consumed per successful roll |
| `recipes/` | `min_station_tier` (default 1), `level_req` | |
| effects | `stat_mod { stat, op, value, duration_seconds?, turns?, target? }`, `heal { amount }`, `damage_over_time { per_turn, turns }`, `shield { amount, turns? }`, `stun { turns }`, `restore_energy { amount }` | `stat` is a `config.stats` name or a modifier stat (`production_chance`, `tick_speed`, `craft_speed`, `xp_gain`, `loot_mult`, `energy_cost`). Consumables use `duration_seconds`, combat powers use `turns`. `target` narrows modifier stats: `global`, `category:<key>`, `equipment:<key>`, `item:<key>`, `biome:<key>` |
| `config.toml` | `combat.category` | The category that gets fight XP (D26) |
| | `combat.damage_roll` | `[lo, hi]` with `0 < lo ≤ hi`: each hit multiplies attack by a uniform roll in the range |
| `combat/` monster powers | `trigger` | `"on_start"`, `{ every_n_turns = N }` or `{ below_hp_pct = 1..99 }` |
| `combat/` biome and difficulty | `unlock = { level = { combat = 3 }, quest = "…" }` | Both parts optional |
| `quests/` | `[[quest_group]]` | `key`, `name`, `description`, `order` (lower first). Every quest's `group` must name one |
| | `objectives[].kind` | `deliver_items { items }`, `produce_items { item, qty }`, `craft_items { item, qty }` (a recipe output or equipment), `defeat_monsters { monster, qty }`, `reach_level { category, level }`, `pay_gold { gold }`, `upgrade_equipment { equipment, level }`, `clear_biome { biome, difficulty, qty }`, `sell_items { item, qty }`, `use_items { item, qty }`. At least one; all must be met |
| | `unlock` | `quests` (all claimed), `any_of` (one claimed), `level` (category levels). Absent = open from the start. Deprecated prerequisites count as met |
| | `count` | `lifetime` (default) or `since_unlock`; not `since_unlock` with `craft_items` on equipment |
| | `rewards` | `gold`, `items`, `equipment` (list of keys), `xp` (per category) |
| `achievements/` | `stat` | `produced:<item>`, `produced_tag:<tag>`, `produced_category:<cat>`, `crafted:<item or equipment>`, `crafted_category:<cat>`, `defeated:<monster>`, `sold:<item>`, `used:<item>`, `cleared:<biome>:<difficulty>`, `battles_won`, `meals_eaten`, `items_sold`, `gold_earned`, `quests_completed` |
| `modifiers/` | `from`, `until` | Full UTC timestamps, `from < until` |

## 4. Validation (`cargo run -p content -- check [--strict] [--dir <path>]`)

The directory is `--dir`, else `$CONTENT_DIR`, else `./content`. Output lines look like
``error[dangling-ref] recipes/furnace.toml: mining.bogus: input `mining.copperr_ore` is not a defined item``, followed by a summary and the `content_version`. The exit code is 1 when there are errors.

| Code | Fails when |
|---|---|
| `parse` | TOML syntax error, unknown field, wrong type, invalid key, or `config.toml` missing |
| `stray-file` | A file outside the layout in §1 (`*.md` docs and generated `_*.png` previews are allowed) |
| `wrong-section` | A section in the wrong directory (e.g. `[[monster]]` in `items/`) |
| `duplicate-key` | A key defined twice (items and equipment share one namespace), or a repeated slot, stat or difficulty |
| `bad-key` | A tag that isn't snake_case |
| `dangling-ref` | A reference to an item, equipment, station, tool, tier, category, monster, biome, loot table, quest, upgrade table or stat that doesn't exist |
| `chance-range` | A chance outside (0, 1] |
| `non-positive-duration` | A duration, `seconds`, `tick_seconds` or `turns` of 0 |
| `empty-outputs` | A producer, recipe, consumable or loot table that yields nothing |
| `non-positive-cost` | A cost of 0, or a recipe or craft with no cost at all |
| `level-curve` | A level curve that doesn't start at 0 and strictly increase |
| `tier-gap` | Equipment tiers not listed as 1, 2, 3… |
| `unreachable-input` | An input, upgrade material or quest item that nothing reachable produces, or a recipe whose station can't be obtained at `min_station_tier`. Reachability is a fixpoint from the starting kit, tracked per equipment tier: producers count only at their own tier, quest rewards only from reachable non-deprecated quests, loot only from biomes whose unlock quest is reachable |
| `quest-cycle` | A loop through `unlock.quests` / `unlock.any_of` |
| `quest-unreachable` | A quest whose unlock can never be met (no chain of claimable quests leads to it) |
| `untradable` | A tradable or gold-valued quest material, a gold-valued untradable item, or `sell_items` on an untradable item (D15) |
| `meal-without-energy` | A `meal` item without a `restore_energy` consumable (D18) |
| `achievement` | Unknown stat, missing category, or tiers that aren't strictly increasing with xp > 0 (D19) |
| `deprecated-produced` | Anything still produces a deprecated item (§6) |
| `bad-slot` | Weapon/armour without a valid slot, or a slot on anything else |
| `bad-value` | Any other out-of-range number (zero weight, level outside the curve, `fee_pct` > 100, …) |
| `modifier-window` | `from` not before `until`, or not a full UTC timestamp |
| `missing-icon` | No `assets/icons/<icon>.png`. **Warning** locally, **error** with `--strict` (CI) |
| `bad-icon` | Not a 32×32 PNG, or a file name that isn't a valid key |
| `missing-scene` | No `assets/scenes/<scene>.png`. **Warning** locally, **error** with `--strict` (CI) |
| `bad-scene` | Not a 96×48 PNG, a file name that isn't a valid key, or a key an icon already uses |

Warnings: `never-produced` (an item or equipment nothing gives), `unused-icon` (an icon no entry uses), `unused-scene`.

Every error code has a broken fixture in `backend/crates/content/tests/fixtures/broken/<case>/`: files overlaid on the valid fixture plus `expect.toml` (`code`, `contains`, optional `strict`, `delete`). A test fails if a code has no fixture.

## 4b. iOS icon seed (`cargo run -p content -- seed-icons --out ios/IdleCrafter/Resources/IconSeed`)

Writes every icon and scene as `<hash>.png` (the names the API serves) and removes stale ones. The app ships this set so the first launch shows icons offline (IOS §6). Rerun it after adding or replacing icons; a stale seed only means a few extra downloads.

## 5. Balance simulator (`cargo run -p content -- simulate [--days 7] [--seed 1] [--step-secs 60] [--dir <path>]`)

- Runs a scripted, greedy player bot (`backend/crates/content/src/sim.rs`) through the content for N simulated days using the real `domain` engine (`Content::rules()`, D25). Use `--release`: a week takes a few seconds.
- Every `--step-secs` the bot settles, claims every ready quest, works on the goals of every open quest, enables tools, crafts and tiers up every piece of equipment it can afford, wears its best gear, keeps stations queued, eats meals when a fight needs energy, fights at the hardest difficulty it wins at least half the time, and quick-sells items nothing uses.
- Reports each claimed quest with its group and time (and the quests still open), time to each category level, gold at the end of each day, gold earned by source and spent by sink, and the energy budget (meals eaten, energy restored/wasted/spent, fights won/lost). The output is deterministic for a seed.
- The market isn't simulated yet (Phase 7), so market fees don't appear.
- In CI on content PRs, the `balance diff` job shows a **before/after diff** of the report in the job summary. That's how you judge a patch.
- `backend/crates/content/tests/engine.rs` fails if the bot can't claim the tutorial (main 001–015) within one simulated day.

### 5.1 Adding a quest objective kind (a new quest mechanic)
1. `domain::rules::Objective`: add the variant. If it's counted, map it to a lifetime stat in `Objective::stat` and give it a target in `counted_target`; otherwise add its check in `actions::quests::goal_progress`.
2. `domain::subscribers::stats`: make sure an event bumps that stat (quests have no subscriber of their own).
3. If claiming should take something (like `deliver_items`), handle it in `actions::quests::claim`.
4. `content::schema::Objective` + the conversion in `content/src/rules.rs` + checks in `validate.rs` (`objective`).
5. This doc (§3.1) and GAME_DESIGN §8, plus a domain unit test and a fixture.

## 6. Patching workflow (buff, nerf, new content)

1. Edit TOML (and add icons).
2. Run `content check` and `content simulate`, and read the diff.
3. Open a PR. CI validates and posts the balance diff.
4. Merge and deploy. The server loads the new `content_version`. Running jobs keep their snapshot, and new actions use the new rules.
5. Patch notes: run `cargo run -p content -- changelog <old_tag> <new_tag>`.
6. To remove something, set `deprecated = true`, never delete it. Players keep the item and can sell it, but nothing new produces it.

## 7. Icons and scenes

- `content/assets/icons/<icon_key>.png`, 32×32 PNG, transparent background. The style rules are in `DESIGN_UI.md`.
- Scenes are 96×48 PNGs in `content/assets/scenes/<scene_key>.png`.
- The art is described as text in `content/assets/art.toml`: materials, shapes, and which key uses which (DESIGN_UI §3). `cargo run -p gen-icons -- --redraw` renders every key listed there again; without `--redraw` only missing files are drawn. A key that is not listed is never overwritten, so hand-drawn art always wins.
- A key with neither a file nor a line in `art.toml` gets a deterministic placeholder. Its silhouette comes from the entry type (equipment kind and slot, tool name, item tags, monster, biome, category, achievement) and the colour from a stable hash of the key. It also rewrites the `_preview.png` contact sheets.
- The build hashes each file and serves it at `/assets/<sha256-16>.png`. The content bundle's `icons` maps every icon and scene key to its URL (`content::image_manifest`).
- `content_version` is the SHA-256 of every content file, icon and scene (sorted by path). Docs (`*.md`), `art.toml`, generated previews and stray files don't count, so editing a README never forces clients to re-download content.

## 8. Legacy conversion (`cargo run -p csv2toml`)

- Converts the old prototype's CSVs in `tools/csv2toml/legacy/` into `content/`. Renames, text fixes, tags and dropped entries live in `tools/csv2toml/legacy_map.toml` (D24).
- It's a **one-shot bootstrap**: it never overwrites an existing file (unless `--force`), and the converted files are hand-maintained afterwards. `--out <dir>` writes elsewhere, `--dry-run` only lists files.
- An unknown item reference or a category that isn't a plain lowercase name stops the conversion with an error (add a rename to the map); nothing is silently dropped.
- Rules: rows sharing (station, tier, output) become one multi-input recipe; tool tiers without legacy outputs inherit the lower tier's outputs; each output chance is the item's legacy probability × the tier's `ProbabilityBoost` (max 1.0); `tick_seconds = 5`; gold values are rounded to integers.
