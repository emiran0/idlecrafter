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

- A producer is an equipment instance (e.g. a pickaxe) that is **enabled**. It ticks every `tick_seconds / modifiers(tick_speed)` (rounded up, at least 1 s). The first tick comes one `tick_seconds` after enabling, and re-enabling never ticks earlier than the instance's kept clock (D27).
- On each tick, for each output entry: chance = `output.chance × modifiers(production_chance)`. On success, add `output.qty` up to `storage_cap`. A producer with `inputs` (a drill's oil) uses them on every roll, whatever it finds (D67). Without them, or when everything it makes is at the cap, the roll doesn't happen and costs nothing. Produced items grant `item.xp × modifiers(xp_gain)` to the item's category.
- Settle: `ticks = floor((min(now, last_settled + offline_cap) − last_settled) / tick_seconds)`. Tick *i* rolls with a counter-based RNG seeded from `(slot_seed, i)`. Producer ticks and station units run on one timeline ordered by time, because they share the inventory. Settling in several steps therefore gives exactly the same result as settling once, as long as each step stays within the offline cap; time beyond the cap is dropped. A 12 h cap at 5 s ticks is about 8.6k ticks per producer, which is cheap in Rust.
- Higher tiers and upgrade levels change chance, quantity, tick speed or cap, as defined per tier in content.

## 4. Crafting (converters)

- A station (furnace, stove, mortar…) runs a **queue** of jobs. Each job is `recipe × count`. Queue length comes from the station's tier.
- Inputs are taken when the job is queued (and the outputs must fit the inventory). Cancelling refunds the inputs for units not yet made, including the unit in progress.
- Jobs aren't offline-capped: they were paid for up front and always run to `now` (D27). Settle completes runs of units in one batch, bounded by the next other event, so a long absence stays cheap and the result is the same as unit by unit.
- Each unit takes `recipe.duration_seconds × modifiers(craft_speed)`. Output and XP are granted per completed unit at settle.
- A job **snapshots** its recipe when queued, so later balance patches don't change running jobs.
- Requirements: category level, station tier.

## 5. Equipment and upgrades

- Equipment is a unique instance: `item_key`, `tier`, `upgrade_level`. It can be a weapon, armour, tool or station.
- Slots are content (`config.equipment_slots`), e.g. weapon, head, chest, legs, feet, hands, trinket. Tools and stations aren't worn; they're placed or enabled.
- Crafting is paid at once and the instance is usable `craft.seconds` later. Tier 1 creates a new instance (up to `max_instances`); tier N upgrades an owned tier N−1 instance in place, keeping its upgrade level (D27).
- Stats = `tier stats × (1 + stat_growth_pct_per_level / 100 × upgrade_level)`. Upgrading to level n costs `round(base × growth^(n−1))` gold and materials, plus `special[n]`.
- An upgrade costs gold + materials (quest materials included), may need a category level, and can have a max level per tier.
- Only weapons and armour are **tradable** on the market; tools and stations are `untradable` (D64). Listed items are unequipped or disabled and held in escrow.
- Multi-instance limits (e.g. at most 3 drills) come from content.

## 6. Energy and cooking

- Energy is the combat resource, with a maximum of `config.energy.max`.
- **Eating cooked meals restores energy.** A meal is a consumable with the effect `restore_energy { amount }` and possibly a timed buff (e.g. +5 % attack for 30 min).
- Passive regen is `config.energy.regen_per_minute`, default `0` (off). Energy is settled on read like everything else, in whole minutes, and stops at the offline cap.
- Timed buffs don't stack: eating the same meal again refreshes its buff (D27).
- Eating raw ingredients does nothing. Only items with a `restore_energy` effect count.
- Cooking is a category: a Stove/Campfire converter turns Farming, Fishing and combat drops into meals. Better meals restore more energy and need a higher Cooking level.
- `POST /items/{key}/use { qty }` eats several meals at once. Energy above the max is wasted, and the API reports how much was wasted.

## 7. Combat

- **Single fights** in v1: pick a biome and difficulty, pay its energy cost, get the result instantly.
- **Biomes**: unlock by combat level and/or quest. Each has difficulties (Normal / Hard / Elite) that multiply monster stats, loot and XP. Each difficulty has a monster pool with weights.
- **Player stats**: `hp, attack, defence, speed, crit_chance, crit_mult` (the list is `config.stats`, extensible in content). Value = `config.combat.player.base` + `per_level` × combat level + equipment + active buffs.
- **Monsters**: level, stats, **buffs** (always-on `stat_mod`) and **powers** (effects with triggers: `on_start`, `every_n_turns`, `below_hp_pct`).
- **Resolution**: the server runs a turn-based auto-battle. Higher speed acts first. Damage = `max(1, atk × rand(config.combat.damage_roll) − def × config.combat.defence_factor)`. Crits multiply damage. There's a turn cap (`config.combat.max_turns`): reaching it counts as a loss. A seeded RNG makes every fight reproducible. The engine gives meaning to the six stats above; difficulty `stat_mult` scales all of them except `crit_chance` and `crit_mult`, and ties in speed go to the player. Monster powers that buff (`stat_mod`, `heal`, `shield`) target the monster; `damage_over_time` and `stun` target the player (D27).
- **Energy cost** = `ceil(difficulty.energy × modifiers(energy_cost))`. Combat XP and the combat level use `config.combat.category` (D26).
- **Win**: loot table rolls, gold, combat XP. `loot_mult` (difficulty × modifiers) scales loot gold and drop quantities; drop chances stay as written. XP = `monster.xp × xp_mult × modifiers(xp_gain)`. **Loss**: only the energy spent (D16).
- The response includes a compact **battle log** (turn, actor, action, value, effects) so the app can animate the fight.
- The **server picks every fight's seed** (OS randomness) and stores it with the battle; the client never chooses it, so it can't shop for wins. The seed replays that one fight (D37).

## 8. Quests

- Quests form a **branching tree** (D31). There is **no accept step**. A quest **opens** as soon as its `unlock` is met:
  - every quest in `unlock.quests` has been claimed;
  - at least one quest in `unlock.any_of` has been claimed (when the list isn't empty);
  - every category level in `unlock.level` is reached.
  A quest with no `unlock` is open from the start.
- Every open quest is tracked at once. When all of its **objectives** are met, the app shows **"Quest complete: claim reward"**: the `QuestReady` event, sent when the goals become met (again, if spent items are gathered back). A quest with no goals never completes. The player **claims** the reward (`POST /quests/{key}/claim`). Claiming can open the next quests in the tree (`QuestUnlocked`).
- Content puts quests in **groups** (`[[quest_group]]`, e.g. Tutorial, Guide), so the app can show tabs or tree sections. The tutorial comes first; late-game "guide" quests show the long-term goals.
- **Progress is derived, never stored.** Counted objectives read lifetime stats (§9). A quest's `count` picks which part counts:
  - `lifetime` (the default): everything the player ever did. It can be ready the moment it opens, and it can't softlock.
  - `since_unlock`: only what happens after it opened. Each stat is snapshotted when the quest opens; a goal added later by a patch counts from when it was first seen.
- Objective types (a quest can list several; all must be met):
  - Counted: `produce_items` (`produced:<item>`), `craft_items` (`crafted:<item or equipment>`, recipe outputs and newly crafted equipment; a tier-up doesn't count), `defeat_monsters` (`defeated:<monster>`), `clear_biome` (`cleared:<biome>:<difficulty>`, fights won there), `sell_items` (`sold:<item>`, quick-sell), `use_items` (`used:<item>`).
  - Checked now: `reach_level`, `upgrade_equipment` (any instance at that level), `deliver_items` and `pay_gold`. The last two are **taken when the reward is claimed**; claiming fails if they are no longer there.
  - `since_unlock` can't be combined with `craft_items` on equipment (the validator refuses it): a piece made earlier wouldn't count, and `max_instances` could forbid making another.
- Pacing: the first ~15 quests teach the loop in minutes (craft a pickaxe → produce → sell → smelt → fish → cook → eat → fight → gear up). Mid-game quests take hours, late-game ones days. Rewards grow to match.
- Rewards: gold, items, equipment (ignores `max_instances`, D27), **quest materials** (untradable, used in upgrades), XP. Unlocks are declared on the unlocked side: a quest's `unlock`, or a biome's `unlock.quest` (that quest is claimed).
- **Changing quests**:
  - Add one: write the TOML; it opens for everyone whose unlock is met on their next request.
  - Patch goals or rewards: takes effect at once, because progress is derived.
  - Remove one: set `deprecated = true`. It disappears; as a prerequisite (of a quest, a biome or a difficulty) it counts as met, so what it unlocked opens; claimed rewards are kept.

## 9. Achievements

- **Lifetime stats** are counters incremented from events, e.g. `produced:<item>`, `produced_category:mining`, `defeated:<monster>`, `battles_won`, `gold_earned`, `meals_eaten`.
- Quest goals read the same stats (`sold:<item>`, `used:<item>` and `cleared:<biome>:<difficulty>` too), so achievements and quests count the same things.
- An achievement has a stat, tiered thresholds ("Mine 1k / 10k / 100k / 1M ore"), a category, and **XP to that category only** (D19).
- They're granted automatically, never claimed. The app shows progress to the next tier.

## 10. Leaderboard

- All-time ranking. Order: **total level ↓, total XP ↓, `reached_at` ↑** (whoever reached that level and XP first ranks higher).
- `player_rank` is updated in the same transaction as XP changes.
- The top page is cached for about 30 s. Your own rank = the number of players ahead of you + 1 (competition ranking: full ties share a rank). Pages are ordered by `user_id` as a last resort so paging is stable.

## 11. Market

- Stackable listings (partial fills) and instance listings (one unit).
- Items are held in escrow when listed. Listings expire after `config.market.listing_hours`, and escrow comes back at the player's next settle (any request). Cancelling returns it at once.
- Instances can be listed only when idle (not equipped, not enabled, no queued jobs); the buyer gets a fresh instance with the same tier and upgrade level.
- The buyer pays at once; the seller receives `total − fee` at their next request (D40).
- A fee of `config.market.fee_pct` is taken from the seller's proceeds, as a gold sink.
- Price and quantity have bounds. You can't buy your own listing. Untradable items can't be listed. Listing and buying need a verified email (D22).
- Quick-sell to the game pays `item.gold_value × config.market.quick_sell_mult`. Quest materials can't be quick-sold.

## 12. Social

- **Friends**: send a request by username, accept, decline, cancel, remove. Lists of friends and pending requests. Limits in config: `friends.max` (checked for both people) and `friends.max_pending` (your outgoing requests). If they already asked you, sending a request makes you friends at once. A declined request can be sent again (D39).
- **Chat**: global channel, max 300 characters (`[chat] max_len`), 5 messages per 10 s, verified email to send. History is kept 30 days. **Personal mute**: the muted user's messages are hidden for you on every device, live and in history (up to `max_mutes`). **Report** a message (spam, abuse, other + an optional note): it goes into the report queue for the admin CLI and the message is kept while the report is open.

## 13. Starting state

Comes from `config.starting_kit`: gold, energy, items and equipment instances.

## 14. Invariants (tested)

- Gold, item quantities and energy are never negative, and gold never overflows.
- Total items + gold only change through defined sources and sinks (property tests for conservation).
- `settle(t1)` followed by `settle(t2)` gives the same result as `settle(t2)` alone (within the offline cap).
- A refused action leaves no trace (only the settle before it).
- A quest can be claimed at most once.
- The same seed gives the same result.
- Every battle ends within `max_turns`.
