# ios/ — SwiftUI app

Read first: `../docs/IOS.md`, `../docs/DESIGN_UI.md`. For auth or token code, also read `../docs/SECURITY.md` (iOS checklist).

## Rules
- iOS 26 minimum, Swift 6 strict concurrency, SwiftUI + `@Observable` + `NavigationStack` + async/await. No Combine, `ObservableObject` or `NavigationView`.
- Never hand-write API types. Regenerate `Packages/APIClient` from `../openapi/openapi.json`.
- Feature packages don't import each other. Shared code goes into `Core`, `DesignSystem`, `GameContent`, `GameState`, `AssetCache` or `Realtime`.
- No hard-coded game content (names, icons, categories). Everything comes from `GameContent` by key.
- Icons only through `PixelIcon(key:)` / `AssetCache`, UI symbols through `GlyphIcon`. No `AsyncImage`; SF Symbols only inside system menus.
- Screens are built from `DesignSystem` (`GameScreen`, `.panel()`, `.buttonStyle(.game())`, `Palette`, `Font.game`), never from `List`, `Form`, glass or capsules (DESIGN_UI §1, §5).
- Sounds and haptics only through `Feedback.shared.play(_:)`, and only when something really happened. Looping decoration uses `.decorativeLoop` so it stops when it should.
- Tokens only in Keychain. No `print`. Use `Logger` with privacy annotations.
- Pull to refresh with `.pullToRefresh`, refused writes with `.showsErrors(of:)` (IOS §4).
- No polling timers for server state. Use `TimelineView` for local progress, and sync on foreground, mutations and WS events, when a visible timer ends, and (Home/Skills only, `.watchesProduction()`) when production can next have moved, at most about every 5 s for all producers together (IOS §5, D49, D60). A timer that reaches zero redraws through `TurnoverSchedule`.
- Paid Apple account (D59). The only capability in use is Sign in with Apple; don't add Push, App Attest or iCloud entitlements before the feature needs them.
- Every new user-facing string goes in the String Catalog (build, then `scripts/sync-strings.py`). Every control gets an accessibility label.
- Feature packages read `GameStore`/`ContentStore` from `Environment` and write through `GameActions` (`GameState` package, D43). No game formulas in the app: if a screen needs a number the server computes, add it to the API (D44).

## Commands
```bash
scripts/test.sh                       # every test, one session ("iPhone 17" by default)
scripts/ui-backend.sh                 # API with fast UI-test content (needs Postgres); then:
TEST_RUNNER_IDLECRAFTER_LIVE_BACKEND=1 scripts/test.sh   # live UI flows too
scripts/sync-strings.py               # after a build: new strings into the catalogs (--check in CI)
xcodebuild -workspace IdleCrafter.xcworkspace -scheme "IdleCrafter (Local)" \
  -destination 'platform=iOS Simulator,name=iPhone 17' -skipPackagePluginValidation build
cargo run -p content -- seed-icons --out ios/IdleCrafter/Resources/IconSeed   # after icon changes (from the repo root)
scripts/draw-art.sh                   # glyphs, sprites and app icon from art/*.toml
```
If `xcode-select` points at the Command Line Tools, prefix with `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer`.
The project file is hand-written (D42): new files in `IdleCrafter/` are picked up automatically; new packages need a package reference, a build file and a product dependency in `project.pbxproj`, a `FileRef` in `IdleCrafter.xcworkspace`, their test target in `IdleCrafter.xctestplan`, and `defaultLocalization: "en"` so their strings are extracted. Package tests use plain `import` (expose test hooks as `package`).
To run the app locally, start the backend first (`cargo run -p api`) and use the Local config.
