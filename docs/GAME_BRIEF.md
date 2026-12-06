# Game brief (v1 content)

Fill this in and I'll turn it into `content/*.toml`. Keep it rough: short words and numbers are fine. Leave a cell empty if you have no opinion; I'll pick something sensible and mark it with a TOML comment so you can see what I chose.
The first row of each table is an *example* (from today's placeholder content). Overwrite it or delete it.

**Speed words** you can use instead of numbers: `instant`, `fast` (seconds), `medium` (minutes), `slow` (hours), `very slow` (a day or more).

---

## 1. Feel
- One-line pitch:
- A typical session (how long, what the player does):
- Early game should take about ___ hours, mid game ___ days, late game ___ weeks.

## 2. Global settings
| Setting | Value |
|---|---|
| Starting gold / items / tools | *10 gold, 10 stone, bare hands* |
| Energy max / starting energy | *100 / 50* |
| Passive energy regen (per minute, 0 = meals only) | *0* |
| Offline progress cap (hours) | *12* |
| Market fee % / listing lifetime (hours) | *5 / 72* |
| Quick-sell price (× item value) | *1.0* |
| Max friends / max pending requests | *100 / 20* |

## 3. Categories (skills)
| Category | What it's about | Level speed | Max level |
|---|---|---|---|
| *Mining* | *ores, stone, smelting* | *medium* | *10* |
|  |  |  |  |

## 4. Items
| Item | Category | Sell value | Tags | Tradable? | Notes |
|---|---|---|---|---|---|
| *Copper Ore* | *Mining* | *4* | *ore* | *yes* | *smelted into Copper Bar* |
|  |  |  |  |  |  |

Quest materials (rare, untradable, used for upgrades and quest rewards):
| Item | Where it comes from | Used for |
|---|---|---|
| *Ancient Whetstone* | *tutorial reward* | *weapon upgrades at levels 5 and 10* |

## 5. Tools (passive producers)
One row per tier. Chances are per roll; "inputs" is what one roll consumes, if anything.
| Tool | Tier | Level req | Makes (item: chance %) | Roll every (s) | Storage cap | Inputs per roll | Craft cost | Max owned |
|---|---|---|---|---|---|---|---|---|
| *Pickaxe* | *1* | *1* | *Stone 50, Copper Ore 25, Iron Ore 10* | *5* | *none* | *none* | *10 Stone* | *1* |
|  |  |  |  |  |  |  |  |  |

## 6. Stations and recipes
**Stations** (timed crafting)
| Station | Tier | Level req | Queue slots | Craft cost |
|---|---|---|---|---|
| *Furnace* | *1* | *1* | *2* | *50 Stone* |
|  |  |  |  |  |

**Recipes**
| Recipe | Station (min tier) | Inputs → Outputs | Time (s) | Level req | XP |
|---|---|---|---|---|---|
| *Copper Bar* | *Furnace (1)* | *1 Copper Ore → 1 Copper Bar* | *1* | *1* | *2* |
|  |  |  |  |  |  |

## 7. Weapons and armour
Stats: `hp, attack, defence, speed, crit_chance, crit_mult`.
| Item | Slot | Tier | Level req (combat) | Stats | Craft cost | Upgrade path |
|---|---|---|---|---|---|---|
| *Copper Sword* | *weapon* | *1* | *1* | *attack +4* | *10 Copper Bar, 20 Stone* | *weapons* |
|  |  |  |  |  |  |  |

Slots available: *weapon, head, chest, legs, feet, hands, trinket* (change if you like).

## 8. Upgrades (equipment levels)
| Upgrade path | Applies to | Max level | Gold cost (start, growth) | Materials (start, growth) | Stat gain per level | Extra items at milestone levels |
|---|---|---|---|---|---|---|
| *weapons* | *all weapons* | *10* | *50, ×1.6* | *5 Iron Bar, ×1.4* | *+8 %* | *L5: 1 Whetstone, L10: 3 Whetstone* |
|  |  |  |  |  |  |  |

## 9. Consumables (meals and potions)
Effects: restore energy, heal, or a timed stat buff.
| Item | Effect | Amount | Duration |
|---|---|---|---|
| *Grilled Trout* | *restore energy* | *8* | *instant* |
| *Fish Stew* | *attack buff* | *×1.05* | *30 min* |
|  |  |  |  |

## 10. Combat
**Biomes**
| Biome | Unlocked by (level / quest) | Monsters (name: weight) | Theme / drops |
|---|---|---|---|
| *Whispering Forest* | *combat 1* | *Slime 30, Rat 30, Wolf 20, Boar 15, Treant 5* | *meat, pelts* |
|  |  |  |  |

**Difficulties** (the same for every biome unless you say otherwise)
| Difficulty | Energy cost | Monster stats × | Loot × | XP × | Unlocked by |
|---|---|---|---|---|---|
| *Normal* | *5* | *1.0* | *1.0* | *1.0* | *biome unlock* |
| *Hard* | *8* | *1.6* | *1.5* | *1.8* | *combat 4* |
| *Elite* | *12* | *2.5* | *2.2* | *3.0* | *tutorial done* |

**Monsters**
| Monster | Biome | Level | Stats | Special (buff / power) | XP | Loot (gold range; item: chance %, qty) |
|---|---|---|---|---|---|---|
| *Wolf* | *Forest* | *2* | *hp 40, atk 7, def 2, spd 4* | *bites twice every 3 turns* | *20* | *2–6 gold; Wolf Meat: 60, 1–2* |
|  |  |  |  |  |  |  |

## 11. Quests
Objective kinds: `craft`, `produce`, `sell`, `use`, `defeat <monster>`, `clear <biome/difficulty> ×N`, `reach level`, `upgrade to level`, `deliver items`, `pay gold`.
| # | Group | Quest | Unlocks after | Objective(s) | Rewards |
|---|---|---|---|---|---|
| *1* | *Tutorial* | *A Real Tool* | *start* | *craft 1 Pickaxe* | *10 gold, 50 Mining XP* |
|  |  |  |  |  |  |

Groups (tabs in the app): *Tutorial, Guide* (add more if you want).

## 12. Achievements
Tracked stats include `produced:<item>`, `crafted:<item>`, `defeated:<monster>`, `battles_won`, `gold_earned`, `meals_eaten`.
| Achievement | Counts (stat) | Tiers (thresholds) | XP per tier | Category for XP |
|---|---|---|---|---|
| *Stone Mason* | *stone produced* | *1k / 10k / 100k* | *300 / 2k / 15k* | *Mining* |
|  |  |  |  |  |

## 13. Events and modifiers (optional)
| Name | Effect | Targets | When |
|---|---|---|---|
| *Double Ore Weekend* | *production ×2* | *Mining tools* | *Sat–Sun* |
|  |  |  |  |

## 14. Anything else
Free notes: things to avoid, inspirations for the feel, open questions.
-
