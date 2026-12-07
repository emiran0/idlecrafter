import DesignSystem
import SwiftUI

@main
struct IdleCrafterApp: App {
    @State private var app = AppDependencies.live()
    @Environment(\.scenePhase) private var scenePhase

    init() {
        Typography.registerFonts()
    }

    var body: some Scene {
        WindowGroup {
            RootView(app: app)
                .environment(\.iconProvider, app.icons)
        }
        .onChange(of: scenePhase) { _, phase in
            if phase == .active { Task { await app.becameActive() } }
        }
    }
}
