# Legacy prototype (reference only)

Old repos: `emiran0/IdleCrafterApp` (SwiftUI) and `emiran0/IdleCrafter-Backend` (FastAPI + SQLAlchemy + Postgres). Nothing is reused except the game content in `GameData/*.csv`, which is converted by `tools/csv2toml`.

## Features to keep (parity checklist)

Boxes are ticked when both the API and the app have them. API status: register/login/current user (Phase 3); starting kit, categories, producers with caps, station crafting, tool crafting and tier-ups with level gates and max instances, enable/disable, quick-sell and the content needed for "can craft" lists all pass as API tests (Phase 4). Market and chat came in Phases 7–8, every screen in Phase 10.

- [x] Register, login, current user
- [x] Starting kit (the player tool + 10 stone)
- [x] Categories with XP and levels (10 levels each in the old data)
- [x] Passive producers with probabilities, resource inputs, storage caps
- [x] Timed item crafting on stations
- [x] Tool crafting and tier upgrades with a category-level gate; multi-instance tools with a maximum count
- [x] Enable/disable tools
- [x] Inventory grouped by category, quick-sell to the game
- [x] Tool and item recipe lists showing "can craft"
- [x] Market: list (escrow, expiry), partial buy, my listings, cancel, price history
- [x] Global chat showing username and level
- [x] App: Info/encyclopaedia, Chat, Categories, Market, Profile (image, settings, change password, privacy policy). The profile image is a generated avatar (no upload API); the privacy policy link appears once `PRIVACY_POLICY_URL` is set (domain pending, D20)

## Old content (to convert)

| File | Rows | Contents |
|---|---|---|
| `ItemData.csv` | 37 | Mining 14, Farming 10, Woodcutting 6, Alchemy 5, Fishing 3 |
| `ToolData.csv` | 26 | player_ultimate, pickaxe T1–3, furnace T1–3, oil extractor T1–3, oil factory, oil silo, drill, excavator, rake T1–3, field, axe T1–3, mortar & pestle T1–3, fishing rod T1–3 |
| `GeneratableItemsData.csv` | 20 | Producer outputs |
| `CraftingRecipesData.csv` | 13 | Converter recipes |
| `ToolCraftingRecipesData.csv` | 17 | Tool recipes with level gates |
| `CategoryLevelData.csv` | 40 | Mining, Woodcutting, Farming, Crafting × 10 levels |
| `usersData.csv` | — | **Do not import.** It holds a plaintext test credential. |

The six content CSVs are kept in `tools/csv2toml/legacy/` and were converted once in Phase 1 (D24, CONTENT §8). What changed on the way:
- **Renamed**: the legacy names were inverted. Mined `mining_copper` → `mining.copper_ore`, smelted `mining_copper_ore` → `mining.copper_bar` (same for iron, silver, gold, titanium); logs are singular (`woodcutting.oak_log`); `player_ultimate` → `core.player_hands`; the `mining_golden_ore` typo → `mining.gold_bar`.
- **Grouped**: rows that share a station, tier and output are one multi-input recipe (silver bar = silver ore + 2 oil; gold bar = gold ore + 10 oil).
- **Derived**: producer chances = item probability × tool-tier `ProbabilityBoost`; tiers without rows inherit the tier below; `tick_seconds = 5` (the old global loop).
- **Dropped** (no mechanic): Oil Silo, Oil Factory, Excavator, and the `Crafting` level category.
- **Filled in by hand**: Fishing Rod recipe and producer (fish chances 20× legacy so Cooking works), Mortar & Pestle recipe and potion recipes, potion effects, Titanium ore on the drill plus a furnace recipe.

## Bugs and anti-patterns we must not repeat

1. Negative quantities accepted. Negative buys stole gold, and negative sell/list/craft duplicated items.
2. No row locking: oversold listings, lost gold updates, stale objects written back from other sessions.
3. Market trade history written in a separate transaction from the transfer.
4. Long-lived, irrevocable JWTs keyed by username. Libraries with known CVEs (`python-jose`) or unmaintained (`passlib`).
5. `detail=str(e)` sent internal errors to clients.
6. No rate limits or length limits.
7. Plaintext credentials committed to git. `.env` copied into the Docker image. Container ran as root.
8. App stored the token in `UserDefaults`, printed it, used plain `http`/`ws`, and built form bodies by string concatenation.
9. No email verification, password reset, password change (stub only) or account deletion.
10. `default=datetime.now()` evaluated once at import. Naive and aware datetimes mixed.
11. Gold stored as a float.
12. Global 5 s loops over every user. Progress only while the server ran. Results not reproducible.
13. Two different `TotalLevel` formulas.
14. Crafting ignored the recipe's tool tier.
15. Composite string foreign keys, denormalised usernames, no uniqueness or `CHECK` constraints.
16. Chat connection list in memory. One dead socket broke the broadcast loop.
17. App polled every 3 s. Content (names, icons) was hard-coded in the app.
