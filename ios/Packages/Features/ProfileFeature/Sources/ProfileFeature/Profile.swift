import APIClient
import Core
import DesignSystem
import GameState
import Observation
import SwiftUI

public typealias Me = Components.Schemas.Me

/// Account endpoints (BACKEND §4). A password change revokes every session and returns new
/// tokens for this device; deletion ends every session.
public protocol ProfileService: Sendable {
    func me() async throws -> Me
    func changePassword(current: String, new: String) async throws -> Credentials
    func deleteAccount(password: String) async throws
}

/// What the profile can ask the app to do (session and navigation are the app's).
public struct ProfileActions {
    public var signIn: (Credentials) throws -> Void
    public var logOut: (_ everywhere: Bool) async -> Void
    /// After deletion: forget everything locally (the server already ended the sessions).
    public var deleted: () -> Void
    public var verifyEmail: () -> Void
    public var achievements: AnyView
    public var encyclopedia: AnyView
    public var inventory: AnyView

    public init(
        signIn: @escaping (Credentials) throws -> Void, logOut: @escaping (Bool) async -> Void,
        deleted: @escaping () -> Void, verifyEmail: @escaping () -> Void,
        achievements: AnyView, encyclopedia: AnyView, inventory: AnyView
    ) {
        self.signIn = signIn
        self.logOut = logOut
        self.deleted = deleted
        self.verifyEmail = verifyEmail
        self.achievements = achievements
        self.encyclopedia = encyclopedia
        self.inventory = inventory
    }
}

@MainActor
@Observable
public final class ProfileModel {
    public private(set) var me: Me?
    public var error: String?
    public var notice: String?
    public private(set) var isBusy = false
    public var currentPassword = ""
    public var newPassword = ""
    public var deletePassword = ""
    @ObservationIgnored private let service: any ProfileService

    public init(service: any ProfileService) {
        self.service = service
    }

    public func load() async {
        do {
            me = try await service.me()
            error = nil
        } catch {
            self.error = AppError(error).message
        }
    }

    public var canChangePassword: Bool {
        !currentPassword.isEmpty && (10...128).contains(newPassword.count) && newPassword != currentPassword && !isBusy
    }

    /// Returns new credentials for this device (other devices are signed out).
    public func changePassword() async -> Credentials? {
        guard canChangePassword else { return nil }
        isBusy = true
        defer { isBusy = false }
        do {
            let c = try await service.changePassword(current: currentPassword, new: newPassword)
            currentPassword = ""
            newPassword = ""
            error = nil
            notice = String(localized: "Password changed. Other devices were signed out.")
            return c
        } catch {
            self.error = AppError(error).message
            return nil
        }
    }

    public func deleteAccount() async -> Bool {
        guard !deletePassword.isEmpty, !isBusy else { return false }
        isBusy = true
        defer { isBusy = false }
        do {
            try await service.deleteAccount(password: deletePassword)
            deletePassword = ""
            return true
        } catch {
            self.error = AppError(error).message
            return false
        }
    }

    public func reset() {
        me = nil
        error = nil
        notice = nil
        currentPassword = ""
        newPassword = ""
        deletePassword = ""
    }
}

/// A generated avatar: initials on a colour from the username (there's no upload API).
public struct Avatar: View {
    let username: String
    let size: CGFloat

    public init(username: String, size: CGFloat = 32) {
        self.username = username
        self.size = size
    }

    public var body: some View {
        Circle()
            .fill(CategoryColor.color(for: username))
            .overlay {
                Text(verbatim: String(username.prefix(1)).uppercased())
                    .font(Typography.display(size * 0.45))
                    .foregroundStyle(.white)
            }
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}

public struct ProfileView: View {
    @Bindable var model: ProfileModel
    let actions: ProfileActions
    let privacyPolicy: URL?
    @Environment(GameStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var confirmDelete = false
    @State private var confirmLogoutAll = false

    public init(model: ProfileModel, actions: ProfileActions, privacyPolicy: URL?) {
        self.model = model
        self.actions = actions
        self.privacyPolicy = privacyPolicy
    }

    public var body: some View {
        NavigationStack {
            Form {
                Section {
                    if let me = model.me {
                        HStack(spacing: 16) {
                            Avatar(username: me.username, size: 56)
                            VStack(alignment: .leading, spacing: 4) {
                                Text(verbatim: me.username).font(Typography.display(20, relativeTo: .title3))
                                    .accessibilityIdentifier("me.username")
                                if let snap = store.snapshot {
                                    Text("Total level \(snap.totalLevel)").font(.caption).foregroundStyle(Palette.textSecondary)
                                }
                            }
                        }
                        LabeledContent("Email") { Text(verbatim: me.email) }
                        if me.emailVerified {
                            Label("Email verified", systemImage: "checkmark.seal.fill").foregroundStyle(Palette.success)
                        } else {
                            Button("Verify your email", action: actions.verifyEmail)
                                .accessibilityIdentifier("profile.verify")
                        }
                        LabeledContent("Playing since") { Text(me.createdAt, style: .date) }
                    } else if model.error == nil {
                        ProgressView()
                    }
                    if let e = model.error { ErrorBanner(e) }
                    if let n = model.notice {
                        Label { Text(verbatim: n) } icon: { Image(systemName: "checkmark.circle") }.foregroundStyle(Palette.success)
                    }
                }
                Section("Game") {
                    NavigationLink { actions.inventory } label: { Label("Inventory", systemImage: "bag") }
                    NavigationLink { actions.achievements } label: { Label("Achievements", systemImage: "trophy") }
                        .accessibilityIdentifier("profile.achievements")
                    NavigationLink { actions.encyclopedia } label: { Label("Encyclopaedia", systemImage: "book") }
                        .accessibilityIdentifier("profile.encyclopedia")
                }
                Section("Change password") {
                    SecureField("Current password", text: $model.currentPassword)
                        .textContentType(.password)
                    SecureField("New password (10+ characters)", text: $model.newPassword)
                        .textContentType(.newPassword)
                    Button("Change password") {
                        Task {
                            if let c = await model.changePassword() {
                                do { try actions.signIn(c) } catch { model.error = AppError(error).message }
                            }
                        }
                    }
                    .disabled(!model.canChangePassword)
                }
                Section {
                    if let privacyPolicy {
                        Link(destination: privacyPolicy) { Label("Privacy policy", systemImage: "hand.raised") }
                    }
                    Link(destination: URL(string: UIApplication.openSettingsURLString)!) {
                        Label("App settings", systemImage: "gearshape")
                    }
                }
                Section {
                    Button("Log out") { Task { await actions.logOut(false) } }
                        .accessibilityIdentifier("logout")
                    Button("Log out on all devices", role: .destructive) { confirmLogoutAll = true }
                }
                Section {
                    SecureField("Password", text: $model.deletePassword)
                        .textContentType(.password)
                    Button("Delete account", role: .destructive) { confirmDelete = true }
                        .disabled(model.deletePassword.isEmpty || model.isBusy)
                } header: {
                    Text("Delete account")
                } footer: {
                    Text("Deletes your account and game data for good. Chat messages you sent are removed.")
                }
            }
            .navigationTitle(Text("Profile"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
            .task { await model.load() }
            .refreshable { await model.load() }
            .confirmationDialog(Text("Log out on all devices?"), isPresented: $confirmLogoutAll, titleVisibility: .visible) {
                Button("Log out everywhere", role: .destructive) { Task { await actions.logOut(true) } }
            }
            .confirmationDialog(Text("Delete your account?"), isPresented: $confirmDelete, titleVisibility: .visible) {
                Button("Delete for good", role: .destructive) {
                    Task { if await model.deleteAccount() { actions.deleted() } }
                }
            } message: {
                Text("This can't be undone.")
            }
        }
    }
}
