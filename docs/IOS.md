# iOS App

## 1. Baseline

- **iOS 26 minimum** (D7), iPhone first. iPad runs the same layouts, adaptively.
- **Swift 6 language mode** with strict concurrency checking. Xcode 26 or newer.
- SwiftUI everywhere. UIKit only for gaps, wrapped in representables.
- Observation (`@Observable`), `NavigationStack` with typed routes (`NavigationLink(value:)`; a page pushed with `NavigationLink(destination:)` breaks the value links inside it), async/await. **No Combine** and no `ObservableObject` in new code.
- No third-party dependencies unless an ADR in `DECISIONS.md` approves one. Apple's `swift-openapi-generator` and runtime are approved.

## 2. Project structure

```
ios/
├── IdleCrafter.xcworkspace        # open this: the project plus every package (their tests join the test plan)
├── IdleCrafter.xcodeproj          # hand-written, synchronized folders (D42); schemes IdleCrafter (Local|Staging|Prod)
├── IdleCrafter/                    # thin app target: App entry, AppDependencies (DI), RootView, assets, Resources/IconSeed
├── IdleCrafterTests/  IdleCrafterUITests/   # app-hosted tests (Keychain, Info.plist), UI tests
├── IdleCrafter.xctestplan          # app, UI and every package's tests
├── scripts/test.sh                 # runs the test plan in one xcodebuild session (CI runs this)
├── Config/                         # Base/Local/Staging/Prod.xcconfig, Info(-Local).plist, Overrides.xcconfig.example
└── Packages/
    ├── APIClient/                  # generated from openapi/openapi.json + middlewares
    ├── Core/                       # AuthStore, KeychainStore, AppEnvironment, Logger, Clock, errors
    ├── AssetCache/                 # icon download, disk and memory cache
    ├── GameContent/                # content bundle, typed views (Typed.swift), lookup by key, ETag refresh
    ├── GameState/                  # GameStore (/me/state snapshot), GameActions, ActionRunner, events, tutorial guide (D43)
    ├── Realtime/                   # WebSocket client, ticket, heartbeat, reconnect, event stream
    ├── DesignSystem/               # colours, fonts, surfaces, controls, PixelIcon, scenes, sound and haptics (DESIGN_UI)
    └── Features/
        ├── AuthFeature/  HomeFeature/  SkillsFeature/  InventoryFeature/  CombatFeature/
        ├── QuestsFeature/  AchievementsFeature/  LeaderboardFeature/  FriendsFeature/
        ├── MarketFeature/  ChatFeature/  ProfileFeature/  EncyclopediaFeature/
```
- Features depend on `Core`, `APIClient`, `GameContent`, `GameState` and `DesignSystem`, **never on other features**. Navigation between features goes through closures and sheets owned by the app target (`MainTabView`: `AppTab`, `AppSheet`).
- `SkillsFeature` holds producers, stations, recipes and equipment crafting; `CombatFeature` holds biomes, fights, the battle replay and the loadout/upgrades (D43).
- Each feature exposes its entry `View` and, where it has state of its own, an `@Observable` model. `GameStore`, `ContentStore` and the icon provider come from `Environment`; gameplay writes go through `GameActions` (shared, implemented by the app in `GameServices.swift`) via an `ActionRunner`; a feature's other endpoints sit behind its own small service protocol.

## 3. Build configurations

| Config | Base URL | Notes |
|---|---|---|
| Local | `http://localhost:8080` (simulator) | `NSAllowsLocalNetworking` only in this config |
| Staging | `https://idlecrafter-staging.gannet-mooneye.ts.net` | Device must be on the tailnet |
| Prod | `https://idlecrafter.rezflixtv.com` | Temporary domain (D54); release build |

The URLs live in the committed `.xcconfig` files (`API_BASE_URL`), reach Info.plist as `ICAPIBaseURL`, and are read by `AppEnvironment`. Nothing is hard-coded in Swift.

**Per-machine settings** go in `Config/Overrides.xcconfig` (git-ignored; copy the `.example`, which explains each value): your team, the bundle id prefix, and a LAN address for the Local backend. Two traps:
- Every configuration includes it, so keep the `[config=Local]` condition on `API_BASE_URL`, or Staging and Prod builds use the LAN address too.
- Don't pick a **Team** in Xcode's Signing & Capabilities: Xcode writes it into `project.pbxproj`, where it overrides Overrides. Drop it from the diff if that happens.

**Toolchain:** Xcode 26+. If `xcode-select -p` points at the Command Line Tools, prefix commands with `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer`. On first open, Xcode asks to **Trust & Enable** the OpenAPIGenerator plugin.

**On your own iPhone:** set the team and bundle id prefix in Overrides, select the phone and run `IdleCrafter (Local)`. The backend must listen on the LAN (`BIND_ADDR=0.0.0.0:8080`), and the phone must allow Local Network access. Sign in with Apple needs the capability on the App ID and a matching `APPLE_CLIENT_ID` on the server (runbook §4). All builds share one bundle id, so installing one replaces the other. Don't add entitlements (Push, App Attest, iCloud) before the feature that needs them.

**TestFlight:** archive `IdleCrafter (Prod)` from `main` and upload it with Xcode's Organizer. It talks to production, so release the server first. `MARKETING_VERSION` follows the server's release tag; raise `CURRENT_PROJECT_VERSION` for every further upload of the same version. `ITSAppUsesNonExemptEncryption` is `NO` because the app only uses the system's encryption; review that before adding any other.

## 4. Networking

- `APIClient` is generated by `swift-openapi-generator` from `openapi/openapi.json`. Never hand-write request types. Regenerate whenever the spec changes.
- Generated at build time by the plugin from `Packages/APIClient/Sources/APIClient/openapi.json` (a symlink to the repo's spec). Operation ids are `<tag>_<handler>`, so calls read `client.authLogin(…)`, `client.marketHistory(…)`.
- Middlewares (outermost first: logging, idempotency, retry, auth):
  - **Auth**: attaches the access token (not on public operations such as `auth_login` and `auth_apple`). On `401`, runs one single-flight refresh, then retries once. If refresh fails, logs out.
  - **Idempotency**: adds an `Idempotency-Key` to mutating calls and reuses it on retry.
  - **Retry**: only idempotent or keyed requests, exponential backoff, at most 2 retries.
  - **Logging**: method, path, status, duration. Never bodies or headers.
- Errors map to a `AppError` enum built from the problem+json `code`. User-facing messages are localized. A request the app itself dropped is `.cancelled` and never shown (`AppError.shown`); refreshes nobody asked for fail quietly.
- Pull to refresh goes through `.pullToRefresh`, never `.refreshable`: SwiftUI cancels the latter when the refreshed data redraws the screen. A refused write shows through `.showsErrors(of: runner)`, which also clears it when the player leaves.
- Features don't call the generated client for logic they own; they declare a small service protocol (e.g. `AuthService`) that the app implements over the client (`LiveServices.swift`), so feature models test against stubs.

## 5. State and sync

- `GameStore` (`GameState` package, `@Observable`, `@MainActor`) holds the latest server snapshot from `/me/state` as a `PlayerSnapshot` (a reshaping of the generated `StateView`, never game logic). Feature views read from it. An older response never replaces a newer state (`settled_at`).
- **No polling.** Sync happens:
  - at launch and when returning to the foreground (`scenePhase`), and on pull to refresh,
  - after every mutation (the response carries the updated state and its events),
  - on WebSocket `player.event` frames (the frame triggers a sync; only friend and market notes are shown as news, gameplay events already came with the response). A frame carrying exactly an event batch this device applied in the last 10 s (the server echoes our own requests) needs no sync and is skipped (D49),
  - after every (re)connect of the socket: delivery is live-only, so refetch `/me/state` and chat history (BACKEND §4). Drop frames whose `seq` was already seen,
  - once when the next visible timer ends: an instance being crafted, a station's whole head job, a buff running out,
  - while Home or a Skills screen is visible (`.watchesProduction()`) and the app is in the foreground: when production can next have moved, at most about every 5 s (`GameStore.productionFloor`; D49, D60). One timer serves every producer and craft, so their number doesn't change the rate. Automatic syncs are never less than 2 s apart (`syncGap`). Producers that can't make anything now (storage full, inputs missing) are left out. A failed sync is retried after 15 s. Nothing runs in the background.
- Progress bars and countdowns are computed locally from server timestamps, corrected by the clock skew of the last state: `JobView.projected(at:)` for the head job, `JobView.endsAt` and `InstanceView.queueEndsAt` for the time left. Producers show a status instead (`Producers.status`, D65). They are display only; the next sync brings the real counts. A row whose timer turns over must sit in a `TurnoverSchedule`: nothing else redraws it.
- Level progress uses the server's `level_xp`/`next_level_xp` (D50); the app has no level curve.
- Event lines (Home's "recent", toasts for level-ups, ready quests and achievements) are summaries of the domain events (`GameEvent.lines`); production is totalled per item.
- **Tutorial guidance**: `TutorialGuide` finds the first open quest of the lowest-ordered quest group and its first unmet goal's objective *kind*; controls mark themselves with `.tutorialHighlight("craft_items", subjects: [...])`, which adds a pulsing outline while that step is active and the control is on screen. `TutorialNote` shows the step above the tab bar; TipKit remembers which ones were closed. A control that already does what the step asks passes `satisfied:` (an enabled producer): no outline, and the step's note is invalidated so it doesn't come back. No quest keys in code.
- Content: `GameContent` loads the cached bundle from disk first, then refreshes `/content` with `If-None-Match`.

## 6. Asset cache (icons and scenes)

- An icon URL is `ASSET_BASE_URL/assets/<hash>.png`. The hash comes from the content bundle.
- `AssetCache` is an actor:
  - Memory: `NSCache<NSString, UIImage>` keyed by hash.
  - Disk: `Library/Caches/icons/<hash>.png`. A file present means it's never re-fetched, because the hash is the version.
  - On a new content version, it diffs the hash set and prefetches only missing hashes in the background, with at most 4 concurrent downloads. Unused hashes are removed after a successful sync.
  - In-flight downloads are de-duplicated (one task per hash).
  - A bundled seed set ships with the app (`Resources/IconSeed/`), so the first launch works offline.
- `PixelIcon(key:)` view: resolves key → hash → image, renders with `.interpolation(.none)`, falls back to a category placeholder, and shows no spinner flicker for cached images.
- Don't use `AsyncImage` for icons. It doesn't give this control over caching.

## 7. Security on device

- Tokens are stored in Keychain (`kSecClassGenericPassword`, `AfterFirstUnlockThisDeviceOnly`). Never in `UserDefaults`, files or logs.
- `Logger` (os) with privacy annotations. No `print`.
- Chat and usernames are rendered as plain `Text(verbatim:)`, without `.textSelection` (it adds the system edit menu: Ask Siri, Translate, …). The message's long-press menu offers Copy, which puts only the message text on the clipboard when the player picks it.
- Password fields use `SecureField` with `.textContentType(.password / .newPassword)` and support password managers.
- Sign in with Apple (D59): `Core.AppleSignIn` makes a fresh nonce for each request, sends Apple only its hash, and hands token, nonce and one-time code to the server. Nothing from Apple is stored on the device. Login and Create account show Apple's own button; a new player then picks a name; deleting a connected account asks Apple again.
- A logout or account-deletion flow wipes the Keychain, caches of user data (not icons), and in-memory stores.

## 8. Apple standards and tools to use

| Area | Use |
|---|---|
| Design | The game's own Workshop look (DESIGN_UI, D56) over standard behaviour: `TabView`, `NavigationStack` and system sheets underneath, swipe back, safe areas, Human Interface Guidelines hit targets. No Liquid Glass chrome, SF Symbols or `List`/`Form` in game screens |
| Accessibility | Dynamic Type, VoiceOver labels on every icon and control, Reduce Motion and Low Power Mode respected (DESIGN_UI §7), 4.5:1 contrast |
| Localization | String Catalogs (`Localizable.xcstrings`), English first, no concatenated strings. After adding strings, build and run `ios/scripts/sync-strings.py` (CI runs `--check`): every key goes into the app's catalog, where `Text("…")` resolves even inside packages (D43) |
| Charts | Swift Charts for market price history and XP graphs |
| Onboarding | TipKit tips that align with the tutorial quests |
| Testing | Swift Testing (`@Test`) for models and services, XCUITest for the main flows, previews with mock stores |
| Privacy | `PrivacyInfo.xcprivacy` (required-reason APIs, data collection), account deletion in-app, privacy policy link |
| Performance | Instruments (SwiftUI, Allocations, Network), avoid view-body work, `LazyVStack`/`List` for long lists |
| AI-assisted dev | Xcode's coding-assistant/MCP integration and the Claude Code iOS Simulator panel for build, run and screenshot checks |
| Later | Push notifications (craft finished), Live Activities and widgets for craft progress, App Attest, App Store release |

## 9. Testing

- Run everything with `ios/scripts/test.sh [simulator]` before a PR. CI only builds the app and checks the string catalogs (D55).
- Every feature model has unit tests against stub services (`RecordingActions`, `FixedStateService`) and the fixtures (`ContentBundle.fixture`, `StateFixture`), which previews use too. `AuthStore`, `AssetCache`, `Realtime` and `GameStore`'s sync timing have their own.
- Package tests use plain `import` (no `@testable`): Xcode builds packages without testability under our configuration names, so expose hooks as `package`. Keychain tests live in the app-hosted `IdleCrafterTests`.
- **Live UI tests** need `ios/scripts/ui-backend.sh` running (real rules, faster clock; D45) and `TEST_RUNNER_IDLECRAFTER_LIVE_BACKEND=1`; otherwise they're skipped. They cover the login screen, the first three tutorial quests, cook → eat → fight, and the encyclopaedia, each with a fresh player. The `-uitest-*` launch arguments remove what would take a test's tap (tips, the verify sheet, the password panel).
