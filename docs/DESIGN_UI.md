# Design, Art and UI

## 1. Visual direction

- **Pixel-art game objects inside a clean, modern iOS shell.** Items, tools, monsters and biomes are crisp pixel art. Navigation, sheets and controls are standard iOS 26 (Liquid Glass bars and sheets, SF Symbols for UI chrome).
- Title and display font: **Audiowide** (from the old app). Body text uses the system font, for legibility and Dynamic Type.
- Light and dark mode are both first-class. Colours are defined as tokens in `DesignSystem`, never inline.

## 2. Colour tokens

| Token | Use |
|---|---|
| `accent` | Primary actions (the old app used red, which stays the default) |
| `surface`, `surfaceRaised` | Cards, list rows |
| `textPrimary`, `textSecondary` | Text |
| `success`, `warning`, `danger` | Results, errors, low energy |
| `energy` | Energy bar and meal effects |
| `rarity.common/uncommon/rare/epic/legendary` | Item borders and name colour (not built yet: content has no rarity field; add one to `items/` first) |
| `category.<key>` | Generated per category from its key (`CategoryColor`, a stable hue), used for headers and XP bars |

## 3. Pixel icon spec

- **32×32 px**, PNG, transparent background, max ~16 colours per icon, 1 px dark outline.
- Light comes from the top-left. No anti-aliasing, no gradients beyond 2–3 shading steps.
- Displayed at integer multiples (e.g. 64 or 96 pt) with `.interpolation(.none)`.
- Kinds and base silhouettes for placeholders: ore (rock chunk), bar (ingot), log, plank, crop, seed, fish, meal (bowl), potion (flask), tool (pick/axe/rod silhouette), station (box with chimney), weapon (blade), armour (chest piece), monster (blob with eyes), biome (landscape tile), quest material (gem with glow).
- File name = icon key: `content/assets/icons/mining.copper_ore.png`.

### Placeholder generator (`tools/gen-icons`)
- For every content entry without an icon file, it generates one deterministically from the key: kind silhouette + category palette + hash-based variation (colour shift, small details).
- It never overwrites existing files. To replace a placeholder, drop in your own PNG with the same name.
- It also outputs `content/assets/icons/_preview.png`, a contact sheet of all icons for quick review.

## 4. Information architecture (tabs)

| Tab | Contents |
|---|---|
| **Home** | Energy bar, active producers summary, crafting queues finishing soon, current main quest card, recent events |
| **Skills** | Category list (level, XP bar) → category screen: level header (level, XP bar, XP to next level), producers (toggle, rate, storage, next-roll countdown), stations (queue), recipes (full-height sheet: recipe list → detail with inputs, outputs, time, count and a pinned Queue button), equipment for that category; toolbar **Items** opens that skill's items |
| **Combat** | Biome map/list (locked/unlocked, difficulty picker, energy cost) → fight → animated battle log → loot summary. Equipment loadout and stats |
| **Market** | Browse/search, item detail with price history chart, create listing (toolbar **New listing** → pick a tradable stack or idle instance, or from an inventory item), my listings |
| **Social** | Chat (long-press a message: Copy, Add as a friend, Mute, Report; drag or tap the messages to hide the keyboard), friends (requests + list), leaderboard (a segmented picker; refreshes on appear after 30 s) |
| **Profile** (top-right avatar) | Account, change password, logout / logout all, delete account, privacy policy, settings, achievements, encyclopaedia, inventory |

Inventory is reachable from the Home toolbar and from Profile. Quests have a persistent card on Home, plus a full list screen.

## 5. Key screens and components

- `DesignSystem`: `PixelIcon`, `ItemTile` (icon, qty badge), `ProgressBar`, `TimedProgressBar` (server timestamps, `TimelineView`), `XPBar`, `EnergyBar`, `GoldLabel`, `StatRow`, `CostView` (inputs with have/need colouring), `QuantityField` (− / typed number / + / Max, clamped to a range; focusing selects the number so typing replaces it, and a Done key above the number pad puts it away; every quantity input), `QuestCard`, `EmptyState`, `LoadingRows` (skeleton), `ErrorBanner`, `NoticeBanner`, `ToastView`, `AdaptiveStack`, `Format` (locale-aware numbers and durations). Feature-owned: `BattleReplayView` (CombatFeature), `PriceChart` (MarketFeature, Swift Charts: average line, min–max band, volume bars).
- **Battle animation**: replay the server log turn by turn (about 0.4 s per turn, tap to skip). Sprites shake or flash on hit, with floating damage numbers. Reduce Motion means an instant summary.
- **Tutorial guidance**: early main quests highlight the relevant control with TipKit tips and a pulsing outline. Guidance ends once the player finishes the tutorial chain.
- **Countdowns** ("Being crafted", "Next roll") are tinted capsules with a pulsing symbol and large monospaced digits, so a running timer stands out in its row.
- Every list has empty, loading (skeleton) and error states.

## 6. Accessibility and copy

- Dynamic Type up to accessibility sizes. Rows with a label and a value use `AdaptiveStack`, which turns into a column at accessibility sizes so numbers never wrap mid-value.
- Every icon has an accessibility label (the item name). Progress bars expose their value.
- Copy is short and friendly, and numbers are formatted per locale (1,000,000 → 1M in compact places).
- Minimum hit target 44×44 pt.

## 7. Art replacement workflow

1. Draw a 32×32 PNG following §3.
2. Save it as `content/assets/icons/<key>.png`, replacing the placeholder.
3. Run `content check`. The next deploy serves it under a new hash, and devices download only that icon.
