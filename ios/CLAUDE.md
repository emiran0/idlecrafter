# ios/ — SwiftUI app

Read first: `../docs/IOS.md`, `../docs/DESIGN_UI.md`. For auth or token code, also read `../docs/SECURITY.md` (iOS checklist).

## Rules
- iOS 26 minimum, Swift 6 strict concurrency, SwiftUI + `@Observable` + `NavigationStack` + async/await. No Combine, `ObservableObject` or `NavigationView`.
- Never hand-write API types. Regenerate `Packages/APIClient` from `../openapi/openapi.json`.
- Feature packages don't import each other. Shared code goes into `Core`, `DesignSystem`, `GameContent`, `AssetCache` or `Realtime`.
- No hard-coded game content (names, icons, categories). Everything comes from `GameContent` by key.
- Icons only through `PixelIcon(key:)` / `AssetCache`. No `AsyncImage` for game icons.
- Tokens only in Keychain. No `print`. Use `Logger` with privacy annotations.
- No polling timers for server state. Use `TimelineView` for local progress, and sync on foreground, mutations and WS events.
- Free Apple account: don't add Push, Sign in with Apple, App Attest or iCloud entitlements.
- Every new user-facing string goes in the String Catalog. Every control gets an accessibility label.

## Commands
```bash
xcodebuild -project IdleCrafter.xcodeproj -scheme "IdleCrafter (Local)" \
  -destination 'platform=iOS Simulator,name=iPhone 17' test
```
To run the app locally, start the backend first (`cargo run -p api`) and use the Local config.
