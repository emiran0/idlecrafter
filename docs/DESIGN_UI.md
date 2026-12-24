# Design, Art and UI

## 1. Visual direction: the Workshop

The game is a workshop at night: dark planks, iron plates with rivets, forge light. Every screen should feel like part of that room (D56).

- **One fixed look.** Always dark, no light mode. The app forces the dark scheme, so system sheets, keyboards and alerts match.
- **Everything is made of something.** Panels are wood, headers and tabs are iron, slots and fields are carved wells. Corners are stepped like pixels. No capsules, no blurred glass, no gradients, no neon.
- **Colour means something.** Ember orange marks the main action and what is selected. Everything else stays quiet.
- **Pixel art stays sharp.** It is scaled without smoothing, and effects step at the art's own pace (12 fps) instead of gliding.

| Font | Use |
|---|---|
| **Pixelify Sans** (`Typography.display`, `Font.digits`) | Titles, buttons, plates, numbers |
| **Alegreya Sans** (`Font.game`) | Sentences, item names in lists, addresses: anything read word by word |

Both are bundled, OFL-licensed, cover Turkish, and scale with Dynamic Type. Our copy of Pixelify Sans has a redrawn "2" and "5" (`ios/scripts/patch-digits.py`), because the originals read as an "S" at small sizes.

## 2. Colour tokens

Defined in `DesignSystem/Theme.swift` (`Palette`), never inline.

| Token | Use |
|---|---|
| `surface`, `surfaceRaised`, `well` | Plank wall, wooden panels, carved slots and fields |
| `woodLight`, `woodDark`, `outline` | Bevels and the dark line around everything |
| `iron`, `ironLight`, `ironDark` | Headers, tab bar, section plates |
| `accent` (`Light`, `Dark`) | Ember: main action, selection |
| `textPrimary`, `textSecondary`, `placeholder`, `textOnBright` | Text; `textOnBright` is for ember, brass and moss faces |
| `success`, `warning`, `danger` | Results, errors, missing inputs |
| `energy` | Brass: energy, gold |
| `CategoryColor(key)` | A muted dye per category, stable for unknown keys, for XP bars and names |

Rarity colours are not built: content has no rarity field.

## 3. Pixel art

| Art | Size | Source | Shipped as |
|---|---|---|---|
| Item, tool, monster, biome, achievement icons | 32×32, transparent, max 16 colours | `content/assets/art.toml` | `content/assets/icons/<key>.png`, served by hash |
| Scenes (one per category and biome) | 96×48, opaque | `content/assets/art.toml` | `content/assets/scenes/<key>.png`, served by hash |
| UI glyphs (tabs, coin, bag, lock…) | 16×16 | `ios/art/glyphs.toml` | in the `DesignSystem` package |
| Player sprite, workshop scene, app icon | 32×32, 96×48 | `ios/art/*.toml` | in the app |

Style: 1 px dark outline, light from the top left, three shading steps (light, base, dark), no anti-aliasing. Shadows lean violet, light leans warm. Materials look like themselves: copper is copper, iron ore is rusty rock with grey metal. Scene backdrops use low-contrast materials, so objects and plates stand out.

**Art is text.** `[materials]` holds the colour ramps, `[shapes]` the drawings, `[icons]` and `[scenes]` say which key uses which shape and materials. The line syntax is documented in `tools/gen-icons/src/art.rs`.

```bash
cargo run -p gen-icons -- --redraw    # game icons and scenes, plus the _preview.png contact sheets
ios/scripts/draw-art.sh               # glyphs, sprites, app icon
cargo run -p content -- seed-icons --out ios/IdleCrafter/Resources/IconSeed   # afterwards
```

**Hand-drawn art always wins.** Delete the key's line in `art.toml`, save your PNG under the same name, run `content check`. Keys without a line and without a file get a placeholder drawn from the key's kind and hash. The next deploy serves changed files under new hashes, and devices download only those.

## 4. Screens

| Tab | Contents |
|---|---|
| **Home** | Workshop scene with gold, total level and energy; the current quest; running producers by kind as working tools (the first 4, then "Show all"; a tap opens the skill); what is being crafted; the 8 biggest stacks and "Open inventory". The clock button at the top left opens recent events |
| **Skills** | A door per skill (scene, level plate, XP bar) → scene header with level and XP, then two tabs (D66). **Work**: producers, one row per kind ("Drill ×3": status such as "2 of 3 working", "Waiting for Oil" or "Storage full", a picture strip of what the running ones use, how often and what they make ("−2 → 5s → +2"; lucky finds only in the info sheet; the stock under an input has an arrow for where it is heading), no sentences and never the word "roll", an info button with outputs and chances, one lever for all; a tap opens each piece); stations (queue, with the time left for the batch and, with several jobs, for all of them; Home shows the same); recipes (sheet: list → detail with inputs, outputs, time, count and a pinned Queue button); weapons and armour owned; equipment to craft (a piece being crafted keeps its row, with a countdown). **Items**: that skill's items by type (their first content tag), with search, a type filter and sorting; a tap opens the item |
| **Combat** | Energy and loadout (worn gear, stats, upgrades with each stat now → after); biome cards with their scene (locked ones are grey with the reason) → difficulty, costs, monsters, Fight → battle → loot |
| **Market** | Browse and search, item detail with price history, new listing (**+**, or from an inventory item), my listings (own entries are marked while browsing and open here) |
| **Social** | Chat (long-press a message: Copy, Add as a friend, Mute, Report), friends (requests and list), leaderboard (refreshes on appear after 30 s) |
| **Profile** (avatar on Home) | Account, inventory, achievements, encyclopaedia, sound and haptics, password (if there is one), log out, delete account, privacy policy |

Inventory opens from Home and Profile; quests from Home. Tapping the selected tab again goes back to its first screen, and swiping from the left edge goes back one screen. The tab bar hides while the keyboard is up.

## 5. Components (`DesignSystem`)

- **Structure** (no scroll bars): `GameScreen` (iron header + scroll, replaces `List`/`Form`/navigation bars), `GameTabBar`, `.gameSheet()`, `.bottomShelf()` for a pinned action, `PlankWall`.
- **Surfaces**: `.panel(.wood/.iron/.well/.lit)`, `.plate()`, `SectionPlate`, `GameSection`, `NotchedRect`.
- **Controls**: `.buttonStyle(.game(.primary/.secondary/.danger))` (the face sinks onto its lip), `.card` for tappable panels, `GlyphButton`, `PrimaryButton`, `.toggleStyle(.lever)`, `NotchedPicker`, `SearchField`, `.fieldStyle()`, `QuantityField` (− / typed number / + / Max, clamped; every quantity input; holding − or + keeps stepping by 1, then 10, 100… up to a tenth of the range).
- **Game**: `PixelIcon`, `GlyphIcon`, `ItemTile`, `ProgressBar` (segmented), `TimedProgressBar` (server timestamps), `XPBar`, `EnergyBar`, `GoldLabel`, `StatRow`, `CostView` (have/need), `QuestCard`, `SceneView`, `SceneHeader`, `EmptyState`, `LoadingRows`, `ErrorBanner`, `NoticeBanner`.
- **Feature-owned**: the battle arena (CombatFeature), `PriceChart` (MarketFeature, Swift Charts).

Every list has empty, loading and error states.

**Tutorial guidance**: the control the current tutorial quest is about gets a pulsing outline, and Skills or Combat (whichever the step belongs to) shows the step as a note above the tab bar until the player closes it. Home shows the quest itself.

## 6. Copy, numbers and layout

- Copy is short and plain. Say what happened and what to do; no exclamation-mark cheer, no jargon.
- Numbers are formatted per locale (`Format`), compact where space is tight (1.2M).
- Rows with a label and a value use `AdaptiveStack`, which turns into a column at accessibility text sizes, so words and numbers never break in the middle.
- Content is at most 720 pt wide, so iPad keeps readable lines. Scenes grow taller with the width.

## 7. Motion, sound and haptics

Effects answer **real events**, never idle time:

| Event | What happens | Sound (`Feedback.Cue`) |
|---|---|---|
| Reward claimed, item sold | Coins fly to the gold counter, the number rolls | `claim`, `coin` |
| Item produced | "+n" with its icon rises off the producer | none (D65) |
| Craft finished, upgrade | Sparks | `hammer` when you start a craft; a station's finished items are only felt, on that skill's page; `upgrade` |
| Level up, achievement, quest ready | A plaque drops in from the top; waits for battles and sheets to end | `levelUp`, `quest` |
| Battle turn | Lunge, hit flash, damage number; a critical hit shakes the arena and throws sparks; the loser falls | `hit`, `crit`, `hurt`, `victory`, `defeat` |
| Action refused | Error banner | `refuse` |

- **Quiet by default**: items a station finishes make no sound, and their haptic belongs to the page of the skill that makes them (`.hearsSkill`). Home has no button clicks either (`quietTaps`; haptics stay): only big moments are heard there (claims, plaques, meals, sales, refusals).
- **Countdowns** open on their full length and end on 0:00, each for half a second (`Format.countdown`).
- **Battle** replays the server's log at about 0.4 s a turn; tap to skip.
- **Ambience**: scenes have embers, leaves, bubbles, dust or steam at 12 fps, and working tools rock. It stops off screen, in the background, in Low Power Mode and with Reduce Motion, and never causes a request.
- **Reduce Motion**: no particles, flights, lunges or shakes; fades only, and battles show the outcome at once.
- **Sound** is on by default, respects the silent switch and mixes with the player's music (ambient audio session). Sound effects and haptics each have a switch in Profile.
- Sounds are synthesised, so they are ours: `cargo run -p gen-sounds -- --out ios/Packages/DesignSystem/Sources/DesignSystem/Resources/Sounds`.

## 8. Accessibility

- Text has at least 4.5:1 contrast on every surface it is used on (tested in `WorkshopTests`).
- Dynamic Type up to the largest accessibility size. Only bars that float over other content are capped.
- Every icon and control has a label; decoration is hidden from VoiceOver. Progress bars expose their value, levers are switches, tabs are tabs.
- Hit targets are at least 44×44 pt.
- Nothing is said by colour, sound or motion alone.
