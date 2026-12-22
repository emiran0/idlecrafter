import Core
import Foundation
import Observation

/// The auth endpoints this feature needs. The app implements it with the generated API client.
public protocol AuthService: Sendable {
    func login(identifier: String, password: String) async throws -> Credentials
    func register(username: String, email: String, password: String) async throws -> Credentials
    /// `username` only for a new player, after `username_required`.
    func signInWithApple(_ apple: AppleCredential, username: String?) async throws -> Credentials
    func verifyEmail(code: String) async throws
    func resendVerification() async throws
    func forgotPassword(email: String) async throws
    func resetPassword(email: String, code: String, newPassword: String) async throws
}

/// Client-side checks that mirror the server's rules (SECURITY §2), so obvious mistakes are
/// caught before a round trip. The server stays the authority.
public enum AuthRules {
    public static func isValidUsername(_ s: String) -> Bool {
        (3...20).contains(s.count) && s.allSatisfy { $0.isASCII && ($0.isLowercase || $0.isNumber || $0 == "_") }
    }

    public static func isValidEmail(_ s: String) -> Bool {
        let parts = s.split(separator: "@", omittingEmptySubsequences: false)
        return parts.count == 2 && !parts[0].isEmpty && parts[1].contains(".") && s.count <= 254
    }

    public static func isValidPassword(_ s: String) -> Bool {
        (10...128).contains(s.count)
    }

    public static func isValidCode(_ s: String) -> Bool {
        s.count == 6 && s.allSatisfy(\.isNumber)
    }
}

/// Login, register, forgot and reset (one navigation stack before sign-in).
@MainActor
@Observable
public final class AuthModel {
    public enum Screen: Hashable {
        case register
        /// A new player who came with Apple.
        case chooseName
        case forgot
        case reset
    }

    public var path: [Screen] = []
    public var identifier = ""
    public var password = ""
    public var username = ""
    public var email = ""
    public var code = ""
    public var newPassword = ""
    public private(set) var isBusy = false
    public private(set) var error: String?
    /// Shown on the login screen after a password reset.
    public private(set) var didResetPassword = false

    /// Waiting for a username. The server accepts it for ten minutes.
    @ObservationIgnored private var apple: AppleCredential?
    @ObservationIgnored private let service: any AuthService
    @ObservationIgnored private let onSignedIn: @MainActor (Credentials) throws -> Void

    public init(service: any AuthService, onSignedIn: @escaping @MainActor (Credentials) throws -> Void) {
        self.service = service
        self.onSignedIn = onSignedIn
    }

    public var canLogIn: Bool { !identifier.trimmed.isEmpty && !password.isEmpty }

    public var canRegister: Bool {
        AuthRules.isValidUsername(username.trimmed.lowercased()) && AuthRules.isValidEmail(email.trimmed)
            && AuthRules.isValidPassword(password)
    }

    public func clearError() { error = nil }

    public func logIn() async {
        guard canLogIn else { return }
        await run {
            let c = try await self.service.login(identifier: self.identifier.trimmed, password: self.password)
            try self.finish(c)
        }
    }

    public func register() async {
        let name = username.trimmed.lowercased()
        guard AuthRules.isValidUsername(name) else {
            error = AppError.server(code: "invalid_username", status: 422, detail: nil).message
            return
        }
        guard AuthRules.isValidEmail(email.trimmed) else {
            error = AppError.server(code: "invalid_email", status: 422, detail: nil).message
            return
        }
        guard AuthRules.isValidPassword(password) else {
            error = AppError.server(code: "weak_password", status: 422, detail: nil).message
            return
        }
        await run {
            let c = try await self.service.register(username: name, email: self.email.trimmed, password: self.password)
            try self.finish(c)
        }
    }

    /// Apple's sheet closed: with a credential, an error, or neither (cancelled).
    public func apple(_ result: Result<AppleCredential, any Error>) async {
        let credential: AppleCredential
        switch result {
        case .success(let c): credential = c
        case .failure(let e):
            error = AppleSignIn.error(e)?.message
            return
        }
        await run {
            do {
                let c = try await self.service.signInWithApple(credential, username: nil)
                try self.finish(c)
            } catch let e as AppError where e.code == "username_required" {
                self.apple = credential
                self.username = ""
                self.path.append(.chooseName)
            } catch let e as AppError where e.code == "email_taken" {
                self.error = String(
                    localized: "You already have an account with this email, but the email isn't verified. Log in and verify it, or reset your password; then Apple works too.",
                    bundle: .module)
            }
        }
    }

    /// Creates the account of a new player who came with Apple.
    public func createWithApple() async {
        guard let apple else { return }
        let name = username.trimmed.lowercased()
        guard AuthRules.isValidUsername(name) else {
            error = AppError.server(code: "invalid_username", status: 422, detail: nil).message
            return
        }
        await run {
            let c = try await self.service.signInWithApple(apple, username: name)
            self.apple = nil
            try self.finish(c)
        }
    }

    public func requestReset() async {
        guard AuthRules.isValidEmail(email.trimmed) else {
            error = AppError.server(code: "invalid_email", status: 422, detail: nil).message
            return
        }
        await run {
            try await self.service.forgotPassword(email: self.email.trimmed)
            self.code = ""
            self.newPassword = ""
            self.path.append(.reset)
        }
    }

    public func resetPassword() async {
        guard AuthRules.isValidCode(code.trimmed) else {
            error = AppError.server(code: "invalid_code", status: 400, detail: nil).message
            return
        }
        guard AuthRules.isValidPassword(newPassword) else {
            error = AppError.server(code: "weak_password", status: 422, detail: nil).message
            return
        }
        await run {
            try await self.service.resetPassword(
                email: self.email.trimmed, code: self.code.trimmed, newPassword: self.newPassword)
            self.identifier = self.email.trimmed
            self.password = ""
            self.newPassword = ""
            self.didResetPassword = true
            self.path = []
        }
    }

    private func finish(_ c: Credentials) throws {
        password = ""
        try onSignedIn(c)
    }

    private func run(_ work: @MainActor () async throws -> Void) async {
        guard !isBusy else { return }
        isBusy = true
        error = nil
        defer { isBusy = false }
        do {
            try await work()
        } catch {
            self.error = AppError(any: error).message
        }
    }
}

/// Email verification (after register, or later from the app). Unverified players can play;
/// the market and chat need it (D22).
@MainActor
@Observable
public final class VerifyEmailModel {
    public var code = ""
    public private(set) var isBusy = false
    public private(set) var error: String?
    public private(set) var codeSent = false
    public private(set) var verified = false

    @ObservationIgnored private let service: any AuthService

    public init(service: any AuthService) {
        self.service = service
    }

    public func verify() async {
        guard AuthRules.isValidCode(code.trimmed) else {
            error = AppError.server(code: "invalid_code", status: 400, detail: nil).message
            return
        }
        await run {
            try await self.service.verifyEmail(code: self.code.trimmed)
            self.verified = true
        }
    }

    public func resend() async {
        await run {
            try await self.service.resendVerification()
            self.codeSent = true
        }
    }

    private func run(_ work: @MainActor () async throws -> Void) async {
        guard !isBusy else { return }
        isBusy = true
        error = nil
        defer { isBusy = false }
        do {
            try await work()
        } catch {
            self.error = AppError(any: error).message
        }
    }
}

extension AppError {
    /// `AppError` as is; anything else is unexpected (the service maps network errors).
    init(any error: any Error) {
        self = (error as? AppError) ?? .unexpected(String(describing: type(of: error)))
    }
}

extension String {
    var trimmed: String { trimmingCharacters(in: .whitespacesAndNewlines) }
}

/// One sheet per model instance.
extension VerifyEmailModel: Identifiable {}
