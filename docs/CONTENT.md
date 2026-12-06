# Content (game data)

`content/` holds **every game rule and definition**. Player data lives in Postgres. Code reads content through typed structs in `backend/crates/content`. The examples below define the schema, and the Rust structs must match them. If you change a schema, update this doc in the same PR.

## 1. Layout

```
content/
├── config.toml                 # global constants (starting kit, energy, market, combat, caps)
├── categories/*.toml           # one file per category (XP curve, display, icon)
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
└── assets/icons/<key>.png      # 32×32 pixel art, filename = icon key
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

[quests]
max_active = 3

[friends]
max = 100
max_pending = 20

[starting_kit]
gold = 10
items = { "mining.stone" = 10 }
equipment = ["core.player_hands"]
first_quest = "main.001_first_stones"
```

```toml
# categories/mining.toml
[category]
key = "mining"
name = "Mining"
icon = "category.mining"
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
# quests/main.toml
[[quest]]
key = "main.001_first_stones"
chain = "main"
title = "First Stones"
text = "Your hands are your first tool. Gather some stone."
objective = { kind = "deliver_items", items = { "mining.stone" = 10 } }
rewards = { gold = 20, items = { "mining.stone" = 10 } }
next = "main.002_a_real_tool"

[[quest]]
key = "main.120_deep_vein"
chain = "main"
title = "The Deep Vein"
requires = ["main.119_iron_will"]
objective = { kind = "produce_items", item = "woodcutting.log", qty = 100_000 }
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

## 4. Validation (`cargo run -p content -- check`)

It fails on any of these:
- Duplicate keys, or a reference to something that doesn't exist (item, equipment, station, loot table, quest, icon).
- Chances outside 0–1, durations ≤ 0, empty outputs, a negative or zero cost.
- Level curves that don't strictly increase, or tiers that aren't contiguous.
- Recipes or quests that can't be reached (an input nothing produces, a requirement that can never be met).
- Quest chains with cycles, or with no path from the starting quest.
- Untradable items used as market currency, quick-sellable quest materials.
- Missing icons (a warning in dev, an error in CI).

## 5. Balance simulator (`cargo run -p content -- simulate`)

- Runs a scripted, greedy player bot through the content for N simulated days using the real `domain` engine.
- Reports time to each category level, time to each main quest, the gold curve, the energy budget (meals cooked vs fights), and market sinks.
- In CI on content PRs, it posts a **before/after diff** of these numbers. That's how you judge a patch.

## 6. Patching workflow (buff, nerf, new content)

1. Edit TOML (and add icons).
2. Run `content check` and `content simulate`, and read the diff.
3. Open a PR. CI validates and posts the balance diff.
4. Merge and deploy. The server loads the new `content_version`. Running jobs keep their snapshot, and new actions use the new rules.
5. Patch notes: run `cargo run -p content -- changelog <old_tag> <new_tag>`.
6. To remove something, set `deprecated = true`, never delete it. Players keep the item and can sell it, but nothing new produces it.

## 7. Icons

- `content/assets/icons/<icon_key>.png`, 32×32 PNG, transparent background. The style rules are in `DESIGN_UI.md`.
- `tools/gen-icons` creates deterministic placeholder pixel icons for every key that doesn't have one yet. It never overwrites an existing file, so your own art always wins.
- The build hashes each file and serves it at `/assets/<sha256-16>.png`. The content bundle maps `icon_key → hash`.
