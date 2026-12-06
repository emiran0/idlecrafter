import APIClient
import AuthFeature
import Core
import DesignSystem
import SwiftUI

/// Placeholder until Home (Phase 10): who's signed in, content and socket status, logout.
struct SignedInView: View {
    let app: AppDependencies
    @State private var me: Components.Schemas.Me?
    @State private var error: String?
    @State private var verifyModel: VerifyEmailModel?
    @State private var offeredVerify = false

    var body: some View {
        NavigationStack {
            List {
                Section {
                    if let me {
                        LabeledContent("Username") { Text(verbatim: me.username) }
                            .accessibilityIdentifier("me.username")
                        LabeledContent("Email") {
                            Text(me.emailVerified ? "Verified" : "Not verified")
                                .foregroundStyle(me.emailVerified ? Palette.success : Palette.warning)
                        }
                        if !me.emailVerified {
                            Button("Verify email") { openVerify() }
                        }
                    } else if let error {
                        ErrorBanner(error)
                    } else {
                        ProgressView()
                    }
                }
                Section("Game") {
                    LabeledContent("Content") { Text(verbatim: app.content.version.map { String($0.prefix(12)) } ?? "—") }
                    LabeledContent("Live updates") {
                        Text(app.socketConnected ? "Connected" : "Offline")
                            .foregroundStyle(app.socketConnected ? Palette.success : Palette.textSecondary)
                    }
                    if let bundle = app.content.bundle {
                        IconStrip(keys: Array(bundle.icons.keys.sorted().prefix(12)))
                    }
                }
                Section {
                    Button("Log out") { Task { await app.logOut(everywhere: false) } }
                        .accessibilityIdentifier("logout")
                    Button("Log out on all devices", role: .destructive) {
                        Task { await app.logOut(everywhere: true) }
                    }
                }
            }
            .navigationTitle(Text("IdleCrafter").font(Typography.display(20)))
            .refreshable { await load() }
        }
        .task { await load() }
        .sheet(item: $verifyModel, onDismiss: { Task { await load() } }) { model in
            VerifyEmailView(model: model) { verifyModel = nil }
        }
    }

    private func load() async {
        do {
            let fresh = try await LiveAuthService.me(client: app.client)
            me = fresh
            error = nil
            // Offer verification once per session (D22: it can wait).
            if !fresh.emailVerified && !offeredVerify {
                offeredVerify = true
                openVerify()
            }
        } catch {
            self.error = AppError(error).message
        }
    }

    private func openVerify() {
        verifyModel = VerifyEmailModel(service: app.authService)
    }
}

private struct IconStrip: View {
    let keys: [String]

    var body: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                ForEach(keys, id: \.self) { PixelIcon(key: $0, size: 48) }
            }
        }
    }
}
