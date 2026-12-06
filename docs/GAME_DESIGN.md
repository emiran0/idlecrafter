# Game Design

These are the rules of the game. **Numbers live in `content/`, not here.** This doc describes the mechanics and formulas, and names the config keys that drive them. Change this doc in the same PR as any rule change.

## 1. Core loop

Gather (producers) → process (converters) → cook (meals) → eat (energy) → fight (loot, materials) → upgrade equipment → unlock harder biomes and better producers. Quests guide the loop, achievements reward volume, and the market and leaderboard add the social layer.

## 2. Categories and levels

- Categories are content: Mining, Woodcutting, Farming, Fishing, Cooking, Alchemy and Combat at launch. Adding one is a content change.
- Each category has XP and a level from its `LevelCurve` (an explicit table or formula parameters).
- **Total level = sum of category levels. Total XP = sum of category XP.** One implementation, in `domain::progression`.
- XP sources: producing or crafting items (`item.xp`), winning fights (`monster.xp`), quest rewards, achievements.

## 3. Production (producers)

- A producer is an equipment instance (e.g. a pickaxe) that is **enabled**. It ticks every `tick_seconds`.
- On each tick, for each output entry: chance = `output.chance × modifiers(production_chance)`. On success, add `output.qty` up to `storage_cap`. If the output needs inputs, it only rolls when the player has them, and consumes them.
- Settle: `ticks = floor((min(now, last_settled + offline_cap) − last_settled) / tick_seconds)`. Tick *i* rolls with a counter-based RNG seeded from `(slot_seed, i)`. Settling in several steps therefore gives exactly the same result as settling once. A 12 h cap at 5 s ticks is about 8.6k ticks per producer, which is cheap in Rust.
- Higher tiers and upgrade levels change chance, quantity, tick speed or cap, as defined per tier in content.

## 4. Crafting (converters)

- A station (furnace, stove, mortar…) runs a **queue** of jobs. Each job is `recipe × count`. Queue length comes from the station's tier.
- Inputs are taken when the job is queued. Cancelling refunds the inputs for units not yet made.
- Each unit takes `recipe.duration_seconds × modifiers(craft_speed)`. Output and XP are granted per completed unit at settle.
- A job **snapshots** its recipe when queued, so later balance patches don't change running jobs.
- Requirements: category level, station tier.

## 5. Equipment and upgrades

- Equipment is a unique instance: `item_key`, `tier`, `upgrade_level`. It can be a weapon, armour, tool or station.
- Slots are content (`config.equipment_slots`), e.g. weapon, head, chest, legs, feet, hands, trinket. Tools and stations aren't worn; they're placed or enabled.
- Stats = `base_stats(tier) + per_level × upgrade_level`, using the scaling rules from content.
- An upgrade costs gold + materials (quest materials included), may need a category level, and can have a max level per tier.
- **Tradable** on the market, unless it's flagged `untradable`. Listed items are unequipped or disabled and held in escrow.
- Multi-instance limits (e.g. at most 3 drills) come from content.

## 6. Energy and cooking

- Energy is the combat resource, with a maximum of `config.energy.max`.
- **Eating cooked meals restores energy.** A meal is a consumable with the effect `restore_energy { amount }` and possibly a timed buff (e.g. +5 % attack for 30 min).
- Passive regen is `config.energy.regen_per_minute`, default `0` (off). Energy is settled on read like everything else.
- Eating raw ingredients does nothing. Only items with a `restore_energy` effect count.
- Cooking is a category: a Stove/Campfire converter turns Farming, Fishing and combat drops into meals. Better meals restore more energy and need a higher Cooking level.
- `POST /items/{key}/use { qty }` eats several meals at once. Energy above the max is wasted, and the API reports how much was wasted.

## 7. Combat

- **Single fights** in v1: pick a biome and difficulty, pay its energy cost, get the result instantly.
- **Biomes**: unlock by combat level and/or quest. Each has difficulties (Normal / Hard / Elite) that multiply monster stats, loot and XP. Each difficulty has a monster pool with weights.
- **Player stats**: `hp, attack, defence, speed, crit_chance, crit_mult` (the list is `config.stats`, extensible in content). Value = `config.combat.player.base` + `per_level` × combat level + equipment + active buffs.
- **Monsters**: level, stats, **buffs** (always-on `stat_mod`) and **powers** (effects with triggers: `on_start`, `every_n_turns`, `below_hp_pct`).
- **Resolution**: the server runs a turn-based auto-battle. Higher speed acts first. Damage = `max(1, atk × rand(0.9..1.1) − def × config.combat.defence_factor)`. Crits multiply damage. There's a turn cap (`config.combat.max_turns`): reaching it counts as a loss. A seeded RNG makes every fight reproducible.
- **Win**: loot table rolls, gold, combat XP. **Loss**: only the energy spent (D16).
- The response includes a compact **battle log** (turn, actor, action, value, effects) so the app can animate the fight.

## 8. Quests

- Quests are content-defined **chains** with prerequisites: one **main chain** plus optional side chains per category.
- They're **direct**: one clear goal each, shown with progress.
- Pacing: the first ~10 quests teach the loop in minutes (collect stone → craft pickaxe → enable it → sell → cook a meal → eat → win a fight). Mid-game quests take hours, late-game quests take days. Rewards grow to match (`reward_scale` curve in the content guide).
- Objective types:
  - `deliver_items`: items are consumed on turn-in.
  - `produce_items`, `craft_items`, `defeat_monsters`, `sell_items` (quick-sell), `use_items` (eat or drink a consumable): counted from when the quest is accepted, via events. `craft_items` counts recipe outputs and crafted equipment.
  - `reach_level`, `pay_gold`, `upgrade_equipment`, `clear_biome` (win N fights in a biome at a difficulty).
- Rewards: gold, items, equipment, **quest materials** (untradable, used in upgrades), XP. Unlocks are declared on the unlocked side (e.g. a biome's `unlock.quest`).
- At most `config.quests.max_active` side quests at once. Main-chain quests auto-accept.

## 9. Achievements

- **Lifetime stats** are counters incremented from events, e.g. `produced:<item>`, `produced_category:mining`, `defeated:<monster>`, `battles_won`, `gold_earned`, `meals_eaten`.
- An achievement has a stat, tiered thresholds ("Mine 1k / 10k / 100k / 1M ore"), a category, and **XP to that category only** (D19).
- They're granted automatically, never claimed. The app shows progress to the next tier.

## 10. Leaderboard

- All-time ranking. Order: **total level ↓, total XP ↓, `reached_at` ↑** (whoever reached that level and XP first ranks higher).
- `player_rank` is updated in the same transaction as XP changes.
- The top page is cached for about 30 s. Your own rank = the number of players ahead of you + 1.

## 11. Market

- Stackable listings (partial fills) and instance listings (one unit).
- Items are held in escrow when listed. Listings expire after `config.market.listing_hours`, and escrow comes back at the player's next settle.
- A fee of `config.market.fee_pct` is taken from the seller's proceeds, as a gold sink.
- Price and quantity have bounds. You can't buy your own listing. Untradable items can't be listed.
- Quick-sell to the game pays `item.gold_value × config.market.quick_sell_mult`. Quest materials can't be quick-sold.

## 12. Social

- **Friends**: send a request by username, accept, decline, cancel, remove. Lists of friends and pending requests. Limits in config: `friends.max`, `friends.max_pending`.
- **Chat**: global channel, max 300 characters, rate-limited. **Personal mute**: the muted user's messages are hidden for you on every device. **Report** a message: it goes into the report queue for the admin CLI.

## 13. Starting state

Comes from `config.starting_kit`: gold, items, equipment instances and the first main quest.

## 14. Invariants (tested)

- Gold, item quantities and energy are never negative, and gold never overflows.
- Total items + gold only change through defined sources and sinks (property tests for conservation).
- `settle(t1)` followed by `settle(t2)` gives the same result as `settle(t2)` alone.
- The same seed gives the same result.
- Every battle ends within `max_turns`.
