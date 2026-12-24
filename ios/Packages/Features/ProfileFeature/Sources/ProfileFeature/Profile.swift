import APIClient
import AuthenticationServices
import Core
import DesignSystem
import GameState
import Observation
import SwiftUI

public typealias Me = Components.Schemas.Me

/// How the player confirms a deletion: accounts connected to Apple use a fresh Apple sign-in.
public enum DeletionProof: Equatable, Sendable {
    case password(String)
    case apple(AppleCredential)
}

/// Account endpoints (BACKEND §4). A password change revokes every session and returns new
/// tokens for this device; deletion ends every session.
public protocol ProfileService: Sendable {
    func me() async throws -> Me
    func changePassword(current: String, new: String) async throws -> Credentials
    func deleteAccount(_ proof: DeletionProof) async throws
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
            self.error = AppError(error).shown ?? self.error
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
            self.error = AppError(error).shown ?? self.error
            return nil
        }
    }

    /// Whether "Delete account" can be tapped. With Apple, its sheet follows the confirmation.
    public var canDelete: Bool {
        guard let me, !isBusy else { return false }
        return me.appleConnected || !deletePassword.isEmpty
    }

    /// `apple` runs Apple's sheet; only accounts connected to Apple need it.
    public func deleteAccount(apple: () async throws -> AppleCredential) async -> Bool {
        guard canDelete, let me else { return false }
        error = nil
        isBusy = true
        defer { isBusy = false }
        do {
            let proof: DeletionProof = me.appleConnected ? .apple(try await apple()) : .password(deletePassword)
            try await service.deleteAccount(proof)
            deletePassword = ""
            return true
        } catch let e as ASAuthorizationError {
            self.error = AppleSignIn.error(e)?.message
            return false
        } catch {
            self.error = AppError(error).shown ?? self.error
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
        Text(verbatim: String(username.prefix(1)).uppercased())
            .font(.custom(Typography.displayFontName, fixedSize: size * 0.6))
            .foregroundStyle(Palette.textOnBright)
            .frame(width: size, height: size)
            .background(NotchedRect(step: 2).fill(CategoryColor.color(for: username)))
            .background(NotchedRect(step: 2).fill(Palette.outline).padding(-3))
            .padding(3)
            .accessibilityHidden(true)
    }
}

/// Pages pushed from the profile. Always by value: a page pushed with `NavigationLink(destination:)`
/// breaks the value links inside it (the encyclopaedia's entries opened the list again).
private enum ProfileRoute: Hashable { case inventory, achievements, encyclopedia }

public struct ProfileView: View {
    @Bindable var model: ProfileModel
    let actions: ProfileActions
    let privacyPolicy: URL?
    @Environment(GameStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @Environment(\.authorizationController) private var authorization
    @State private var confirmDelete = false
    @State private var confirmLogoutAll = false

    public init(model: ProfileModel, actions: ProfileActions, privacyPolicy: URL?) {
        self.model = model
        self.actions = actions
        self.privacyPolicy = privacyPolicy
    }

    public var body: some View {
        NavigationStack {
            GameScreen(Text("Profile")) {
                Button("Done") { dismiss() }.buttonStyle(.game())
            } content: {
                account
                GameSection("Game") {
                    link("Inventory", .bag, .inventory)
                    link("Achievements", .trophy, .achievements)
                        .accessibilityIdentifier("profile.achievements")
                    link("Encyclopaedia", .book, .encyclopedia)
                        .accessibilityIdentifier("profile.encyclopedia")
                }
                SettingsSection()
                if model.me?.hasPassword != false {
                    GameSection("Change password") {
                        SecureField("Current password", text: $model.currentPassword, prompt: Text("Current password").foregroundStyle(Palette.placeholder))
                            .textContentType(.password)
                            .fieldStyle()
                        SecureField("New password (10+ characters)", text: $model.newPassword, prompt: Text("New password (10+ characters)").foregroundStyle(Palette.placeholder))
                            .textContentType(.newPassword)
                            .fieldStyle()
                        Button("Change password") {
                            Task {
                                if let c = await model.changePassword() {
                                    do { try actions.signIn(c) } catch { model.error = AppError(error).message }
                                }
                            }
                        }
                        .buttonStyle(.game(wide: true))
                        .disabled(!model.canChangePassword)
                    }
                }
                GameSection("Session") {
                    Button { Task { await actions.logOut(false) } } label: { GlyphLabel("Log out", .exit) }
                        .buttonStyle(.game(wide: true))
                        .accessibilityIdentifier("logout")
                    Button("Log out on all devices", role: .destructive) { confirmLogoutAll = true }
                        .buttonStyle(.game(wide: true))
                }
                GameSection("Delete account") {
                    Text("Deletes your account and game data for good. Chat messages you sent are removed.")
                        .font(.game(.callout)).foregroundStyle(Palette.textSecondary)
                    if model.me?.appleConnected == true {
                        Text("You'll confirm it with Apple.")
                            .font(.game(.callout)).foregroundStyle(Palette.textSecondary)
                    } else {
                        SecureField("Password", text: $model.deletePassword, prompt: Text("Password").foregroundStyle(Palette.placeholder))
                            .textContentType(.password)
                            .fieldStyle()
                    }
                    Button("Delete account", role: .destructive) { confirmDelete = true }
                        .buttonStyle(.game(.danger, wide: true))
                        .disabled(!model.canDelete)
                        .accessibilityIdentifier("profile.delete")
                }
                if let privacyPolicy {
                    Link(destination: privacyPolicy) { Text("Privacy policy") }.buttonStyle(.game(wide: true))
                }
                Link(destination: URL(string: UIApplication.openSettingsURLString)!) {
                    GlyphLabel("App settings", .gear)
                }
                .buttonStyle(.game(wide: true))
            }
            .navigationDestination(for: ProfileRoute.self) { route in
                switch route {
                case .inventory: actions.inventory
                case .achievements: actions.achievements
                case .encyclopedia: actions.encyclopedia
                }
            }
            .task { await model.load() }
            .pullToRefresh { await model.load() }
            .confirmationDialog(Text("Log out on all devices?"), isPresented: $confirmLogoutAll, titleVisibility: .visible) {
                Button("Log out everywhere", role: .destructive) { Task { await actions.logOut(true) } }
            }
            .confirmationDialog(Text("Delete your account?"), isPresented: $confirmDelete, titleVisibility: .visible) {
                Button("Delete for good", role: .destructive) {
                    Task { if await model.deleteAccount(apple: confirmWithApple) { actions.deleted() } }
                }
            } message: {
                Text("This can't be undone.")
            }
        }
    }

    private func confirmWithApple() async throws -> AppleCredential {
        let signIn = AppleSignIn()
        let request = ASAuthorizationAppleIDProvider().createRequest()
        signIn.prepare(request)
        guard case .appleID(let apple) = try await authorization.performRequest(request) else {
            throw ASAuthorizationError(.invalidResponse)
        }
        return try signIn.credential(from: apple)
    }

    @ViewBuilder
    private var account: some View {
        GameSection {
            if let me = model.me {
                HStack(spacing: 14) {
                    Avatar(username: me.username, size: 52)
                    VStack(alignment: .leading, spacing: 4) {
                        Text(verbatim: me.username).font(Typography.display(22, relativeTo: .title3))
                            .accessibilityIdentifier("me.username")
                        if let snap = store.snapshot {
                            Text("Total level \(snap.totalLevel)").font(.game(.callout)).foregroundStyle(Palette.textSecondary)
                        }
                    }
                }
                Groove()
                StatRow(label: String(localized: "Email"), value: me.email, plain: true)
                if me.emailVerified {
                    GlyphLabel("Email verified", .check, size: 18).foregroundStyle(Palette.success)
                } else {
                    Button("Verify your email", action: actions.verifyEmail)
                        .buttonStyle(.game(.primary, wide: true))
                        .accessibilityIdentifier("profile.verify")
                }
                if me.appleConnected {
                    StatRow(label: String(localized: "Sign in with Apple"), value: String(localized: "Connected"), plain: true)
                }
                StatRow(label: String(localized: "Playing since"), value: me.createdAt.formatted(date: .abbreviated, time: .omitted))
            } else if model.error == nil {
                WorkingDots(color: Palette.accent)
            }
            if let e = model.error { ErrorBanner(e) }
            if let n = model.notice { NoticeBanner(verbatim: n) }
        }
    }

    private func link(_ title: LocalizedStringKey, _ glyph: Glyph, _ route: ProfileRoute) -> some View {
        NavigationLink(value: route) {
            HStack {
                GlyphLabel(title, glyph, size: 24)
                Spacer(minLength: 0)
                GlyphIcon(.right, size: 14)
            }
            .frame(minHeight: 44)
        }
        .buttonStyle(.card)
    }
}

/// Sound and haptics, kept on this device.
struct SettingsSection: View {
    @Bindable private var feedback = Feedback.shared

    var body: some View {
        GameSection("Sound and touch") {
            row("Sound effects", .sound, $feedback.soundOn).accessibilityIdentifier("settings.sound")
            row("Haptics", .haptics, $feedback.hapticsOn).accessibilityIdentifier("settings.haptics")
        }
    }

    private func row(_ title: LocalizedStringKey, _ glyph: Glyph, _ on: Binding<Bool>) -> some View {
        HStack {
            GlyphLabel(title, glyph, size: 24).accessibilityHidden(true)
            Spacer(minLength: 0)
            Toggle(title, isOn: on).toggleStyle(.lever)
        }
    }
}
