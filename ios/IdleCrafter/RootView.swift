import AuthFeature
import SwiftUI

/// Signed out → the auth flow; signed in → the game.
struct RootView: View {
    let app: AppDependencies

    var body: some View {
        switch app.auth.state {
        case .signedOut:
            AuthFlowView(model: app.authModel)
        case .signedIn:
            MainTabView(app: app)
        }
    }
}
