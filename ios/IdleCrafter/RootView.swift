import AuthFeature
import DesignSystem
import SwiftUI

/// Signed out → the auth flow; signed in → the game.
struct RootView: View {
    let app: AppDependencies
    /// UI tests type their own passwords (`-uitest-no-password-autofill`, D45).
    private static let noPasswordAutofill =
        ProcessInfo.processInfo.arguments.contains("-uitest-no-password-autofill")

    var body: some View {
        screen
            // One fixed look (D56), whatever the system appearance.
            .preferredColorScheme(.dark)
            .tint(Palette.accent)
    }

    @ViewBuilder
    private var screen: some View {
        switch app.auth.state {
        case .signedOut:
            AuthFlowView(model: app.authModel)
                .environment(\.suggestsStrongPasswords, !Self.noPasswordAutofill)
        case .signedIn:
            MainTabView(app: app)
        }
    }
}
