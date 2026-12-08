import Core
import DesignSystem
import GameState
import SwiftUI
import TipKit

@main
struct IdleCrafterApp: App {
    @State private var app: AppDependencies = {
        let app = AppDependencies.live()
        // UI tests start signed out, whatever an earlier run left in the Keychain.
        if ProcessInfo.processInfo.arguments.contains("-uitest-signed-out") { app.auth.signOut() }
        return app
    }()
    @Environment(\.scenePhase) private var scenePhase

    init() {
        Typography.registerFonts()
        // Tutorial tips (DESIGN_UI §5). UI tests hide them: a popover takes the first tap.
        if ProcessInfo.processInfo.arguments.contains("-uitest-no-tips") {
            Tips.hideAllTipsForTesting()
        }
        do {
            try Tips.configure([.displayFrequency(.immediate)])
        } catch {
            Log.content.error("tips unavailable")
        }
    }

    var body: some Scene {
        WindowGroup {
            RootView(app: app)
                .environment(\.iconProvider, app.icons)
                .environment(app.store)
                .environment(app.content)
                .environment(\.gameActions, app.gameService)
        }
        .onChange(of: scenePhase) { _, phase in
            app.store.setActive(phase == .active)
            if phase == .active { Task { await app.becameActive() } }
        }
    }
}
