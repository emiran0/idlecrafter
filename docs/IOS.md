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

The URLs live in `.xcconfig` files (`API_BASE_URL`) and reach Info.plist as `ICAPIBaseURL`; `AppEnvironment` reads them at runtime. Nothing is hard-coded in Swift. `Info-Local.plist` (Local only) adds `NSAllowsLocalNetworking`; Staging and Prod have no ATS exceptions.

**Per-machine settings** go in `Config/Overrides.xcconfig` (git-ignored; copy the `.example`): `DEVELOPMENT_TEAM`, `IC_BUNDLE_ID_PREFIX` (free teams need a unique bundle id) and, to reach a local backend from a phone, `API_BASE_URL[config=Local] = http:/$()/<your Mac's LAN IP>:8080` (`/$()/` because `//` starts an xcconfig comment). Overrides is included by every configuration: keep the `[config=Local]` condition, or Staging and Prod builds would use the LAN address too. Server URLs stay in the committed xcconfigs (D54). The team is not in `project.pbxproj`: a value set there on the target overrides every xcconfig, so Overrides would be ignored. Picking a **Team** in Xcode's Signing & Capabilities writes it back into the project file; change it in Overrides instead (and drop it from the diff if Xcode added it). Your team id is the `OU` of your signing certificate: `security find-certificate -c "Apple Development" -p | openssl x509 -noout -subject`.

**Toolchain:** Xcode 26+. If `xcode-select -p` points at the Command Line Tools, prefix commands with `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer` (or run `sudo xcode-select -s /Applications/Xcode.app`). On first open, Xcode asks to **Trust & Enable** the OpenAPIGenerator plugin.

**Apple account (D59):** paid. The app has the Sign in with Apple entitlement (`Config/IdleCrafter.entitlements`), so your team needs that capability on the App ID (runbook 6.7) and the server needs the matching `APPLE_CLIENT_ID`. With a free team, set `IC_ENTITLEMENTS =` in Overrides: everything but Apple sign-in works, and the profile expires every 7 days. The simulator needs no signing, only an Apple Account signed in under Settings to try the button. To run on your own iPhone: add your Apple ID in Xcode → Settings → Accounts; put your team id and a unique `IC_BUNDLE_ID_PREFIX` in `Overrides.xcconfig`; for the Local backend also set your Mac's LAN `API_BASE_URL[config=Local]` and run the API with `BIND_ADDR=0.0.0.0:8080`; select your iPhone and run `IdleCrafter (Local)`; on the phone, trust the developer in Settings → General → VPN & Device Management, and allow Local Network access when asked. Push, App Attest and iCloud are not used yet: don't add their entitlements before the feature.

**TestFlight:** archive `IdleCrafter (Prod)` from `main` and upload it with Xcode's Organizer or `xcodebuild -exportArchive` (method `app-store-connect`). It talks to production, so deploy the server release first. `MARKETING_VERSION` follows the server's release tag; raise `CURRENT_PROJECT_VERSION` for every further upload of the same version. `ITSAppUsesNonExemptEncryption` is `NO` in `Info.plist` because the app only uses the system's encryption (HTTPS, Keychain, CryptoKit hashes); review it before adding any other. All builds share one bundle id, so installing one replaces the other on the phone.

## 4. Networking

- `APIClient` is generated by `swift-openapi-generator` from `openapi/openapi.json`. Never hand-write request types. Regenerate whenever the spec changes.
- Generated at build time by the plugin from `Packages/APIClient/Sources/APIClient/openapi.json` (a symlink to the repo's spec). Operation ids are `<tag>_<handler>`, so calls read `client.authLogin(…)`, `client.marketHistory(…)`.
- Middlewares (outermost first: logging, idempotency, retry, auth):
  - **Auth**: attaches the access token (not on public operations such as `auth_login` and `auth_apple`). On `401`, runs one single-flight refresh, then retries once. If refresh fails, logs out.
  - **Idempotency**: adds an `Idempotency-Key` to mutating calls and reuses it on retry.
  - **Retry**: only idempotent or keyed requests, exponential backoff, at most 2 retries.
  - **Logging**: method, path, status, duration. Never bodies or headers.
- Errors map to a `AppError` enum built from the problem+json `code`. User-facing messages are localized.
- Features don't call the generated client for logic they own; they declare a small service protocol (e.g. `AuthService`) that the app implements over the client (`LiveServices.swift`), so feature models test against stubs.

## 5. State and sync

- `GameStore` (`GameState` package, `@Observable`, `@MainActor`) holds the latest server snapshot from `/me/state` as a `PlayerSnapshot` (a reshaping of the generated `StateView`, never game logic). Feature views read from it. An older response never replaces a newer state (`settled_at`).
- **No polling.** Sync happens:
  - at launch and when returning to the foreground (`scenePhase`), and on pull to refresh,
  - after every mutation (the response carries the updated state and its events),
  - on WebSocket `player.event` frames (the frame triggers a sync; only friend and market notes are shown as news, gameplay events already came with the response). A frame carrying exactly an event batch this device applied in the last 10 s (the server echoes our own requests) needs no sync and is skipped (D49),
  - after every (re)connect of the socket: delivery is live-only, so refetch `/me/state` and chat history (BACKEND §4). Drop frames whose `seq` was already seen,
  - once when the next visible timer ends: an instance being crafted, a station's whole head job, a buff running out,
  - while a screen that shows production is on screen (Home and the Skills screens mark themselves with `.watchesProduction()`) and the app is in the foreground: when production can next have moved (an enabled producer's `next_tick_at`, the end of a station's current unit), at most about every 5 s (`GameStore.productionFloor`, D49, D60). One timer serves every producer and craft, and one sync brings them all up to date, so their number doesn't change the rate. Automatic syncs are never less than 2 s apart (`syncGap`). Producers whose outputs are all at their storage cap are left out (they can't change anything). A failed sync is retried after 15 s on those screens, and on any screen once a timer has ended. Nothing runs in the background.
- Progress bars and timers are computed locally from server timestamps (`next_tick_at`, `unit_started_at`, `ready_at`) using `TimelineView`, corrected by the server/device clock skew of the last state. A station's head job rolls its `done/count` and bar over to the next unit locally (`JobView.projected(at:)`, display only); the next sync brings the server's counts. The time left for a batch (`JobView.endsAt`) and for a whole queue (`InstanceView.queueEndsAt`) is the sum of the server's fixed unit times. A producer's countdown starts over at each roll the same way (`InstanceView.nextRoll(at:)`, from `next_tick_at` and `tick_seconds`, D60). `TurnoverSchedule` redraws such a row only when its timer turns over; the seconds are ticked by the system (`Text(timerInterval:)`). A view that depends on a time having passed must sit in one: nothing else redraws it.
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

- A unit test for every feature model or its display logic, against stub services (`RecordingActions`, `FixedStateService`) and the fixture content/state (`ContentBundle.fixture`, `StateFixture`), which previews use too.
- `AuthStore`: refresh single-flight, logout on refresh failure, Keychain round-trip.
- `AssetCache`: a known hash is never re-requested, concurrent requests are de-duplicated, eviction after sync.
- `Realtime`: reconnect backoff, heartbeat timeout.
- `GameStore` sync timing (D49): production syncs only while watched, the 5 s floor, the 2 s gap, requests per minute with many producers and crafts (D60), retries of ended timers, nothing in the background, full producers skipped, echo batches skipped only within their window; `JobView.projected(at:)`; the end of a queue of several jobs; level progress from the server fields (D50).
- `DesignSystem`: `QuantityInput` parsing and clamping (the `QuantityField` logic).
- Run everything with `ios/scripts/test.sh [simulator]` (one `xcodebuild -workspace` session). Package tests only join the plan through the workspace, and they use plain `import` (no `@testable`): Xcode builds packages without testability under our custom configuration names, so tests see `public`/`package` API only. Keychain tests live in the app-hosted `IdleCrafterTests`.
- The live UI tests need the backend on `localhost:8080` started with `ios/scripts/ui-backend.sh` (real rules, faster clock, a starting kit with a stove and trout; D45) and `TEST_RUNNER_IDLECRAFTER_LIVE_BACKEND=1` in the environment; otherwise they're skipped. They launch the app with `-uitest-signed-out` and `-uitest-no-tips`.
- UI tests: the login screen; the first three tutorial quests (craft, produce, sell, typing the quantity into `QuantityField`); cook, eat and fight (through the recipe list and detail page); the encyclopaedia from Profile through an entry to one of its materials and back. Every live flow registers a fresh player. Launch arguments `-uitest-signed-out`, `-uitest-no-tips`, `-uitest-no-verify-offer` and `-uitest-no-password-autofill` remove what would otherwise take a test's tap (D45).
- CI only builds the app (`xcodebuild build` on an iPhone simulator) and runs `sync-strings.py --check` (D55). Every test, the live UI flows included, runs locally before a PR with `ios/scripts/test.sh`; staging is where a release is tried on a device.
