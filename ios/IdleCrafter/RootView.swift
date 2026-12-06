import AuthFeature
import SwiftUI

/// Signed out → the auth flow; signed in → the game (Home arrives in Phase 10).
struct RootView: View {
    let app: AppDependencies

    var body: some View {
        switch app.auth.state {
        case .signedOut:
            AuthFlowView(model: app.authModel)
        case .signedIn:
            SignedInView(app: app)
        }
    }
}
