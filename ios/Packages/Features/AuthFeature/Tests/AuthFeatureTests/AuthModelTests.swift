import AuthenticationServices
import Core
import Foundation
import Synchronization
import Testing

import AuthFeature

private final class StubService: AuthService {
    let calls = Mutex<[String]>([])
    let failWith = Mutex<AppError?>(nil)
    let isNewPlayer: Bool

    init(isNewPlayer: Bool = false) { self.isNewPlayer = isNewPlayer }

    private func record(_ s: String) throws {
        calls.withLock { $0.append(s) }
        if let e = failWith.withLock({ $0 }) { throw e }
    }

    private var creds: Credentials {
        Credentials(
            userID: UUID(), accessToken: "a", refreshToken: "r", accessExpiresAt: .now,
            refreshExpiresAt: .now)
    }

    func login(identifier: String, password: String) async throws -> Credentials {
        try record("login \(identifier)")
        return creds
    }

    func register(username: String, email: String, password: String) async throws -> Credentials {
        try record("register \(username) \(email)")
        return creds
    }

    func signInWithApple(_ apple: AppleCredential, username: String?) async throws -> Credentials {
        try record("apple \(apple.identityToken) \(username ?? "-")")
        if username == nil, isNewPlayer { throw AppError.server(code: "username_required", status: 409, detail: nil) }
        return creds
    }

    func verifyEmail(code: String) async throws { try record("verify \(code)") }
    func resendVerification() async throws { try record("resend") }
    func forgotPassword(email: String) async throws { try record("forgot \(email)") }

    func resetPassword(email: String, code: String, newPassword: String) async throws {
        try record("reset \(email) \(code)")
    }
}

@MainActor
struct AuthModelTests {
    @Test func rules() {
        #expect(AuthRules.isValidUsername("crafter_1"))
        #expect(!AuthRules.isValidUsername("ab"))
        #expect(!AuthRules.isValidUsername("Has Space"))
        #expect(!AuthRules.isValidUsername("ünï"))
        #expect(AuthRules.isValidEmail("a@b.co"))
        #expect(!AuthRules.isValidEmail("a@b"))
        #expect(!AuthRules.isValidEmail("@b.co"))
        #expect(AuthRules.isValidPassword(String(repeating: "x", count: 10)))
        #expect(!AuthRules.isValidPassword("short"))
        #expect(AuthRules.isValidCode("123456"))
        #expect(!AuthRules.isValidCode("12345a"))
    }

    @Test func loginSignsInAndClearsThePassword() async {
        let service = StubService()
        var signedIn = 0
        let m = AuthModel(service: service) { _ in signedIn += 1 }
        #expect(!m.canLogIn)
        m.identifier = "  alice "
        m.password = "correct horse battery"
        await m.logIn()
        #expect(signedIn == 1)
        #expect(m.password.isEmpty)
        #expect(service.calls.withLock { $0 } == ["login alice"])
    }

    @Test func serverErrorsBecomeMessages() async {
        let service = StubService()
        service.failWith.withLock { $0 = .server(code: "invalid_credentials", status: 401, detail: nil) }
        let m = AuthModel(service: service) { _ in Issue.record("must not sign in") }
        m.identifier = "alice"
        m.password = "wrong password"
        await m.logIn()
        #expect(m.error == AppError.server(code: "invalid_credentials", status: 401, detail: nil).message)
        #expect(!m.isBusy)
    }

    @Test func registerValidatesBeforeCallingTheServer() async {
        let service = StubService()
        var signedIn = 0
        let m = AuthModel(service: service) { _ in signedIn += 1 }
        m.username = "x"
        m.email = "alice@example.com"
        m.password = "correct horse battery"
        await m.register()
        #expect(m.error != nil)
        #expect(service.calls.withLock { $0 }.isEmpty)
        m.username = "Alice_1"
        await m.register()
        #expect(signedIn == 1)
        #expect(service.calls.withLock { $0 } == ["register alice_1 alice@example.com"])
    }

    private let credential = AppleCredential(identityToken: "token", nonce: "n", authorizationCode: "c")

    @Test func appleSignsAKnownPlayerIn() async {
        let service = StubService()
        var signedIn = 0
        let m = AuthModel(service: service) { _ in signedIn += 1 }
        await m.apple(.success(credential))
        #expect(signedIn == 1)
        #expect(m.path.isEmpty)
        #expect(service.calls.withLock { $0 } == ["apple token -"])
    }

    @Test func appleAsksANewPlayerForAName() async {
        let service = StubService(isNewPlayer: true)
        var signedIn = 0
        let m = AuthModel(service: service) { _ in signedIn += 1 }
        await m.apple(.success(credential))
        #expect(m.path == [.chooseName])
        #expect(m.error == nil)
        m.username = "x"
        await m.createWithApple()
        #expect(m.error != nil)
        m.username = " Alice_1 "
        await m.createWithApple()
        #expect(signedIn == 1)
        #expect(service.calls.withLock { $0 } == ["apple token -", "apple token alice_1"])
    }

    @Test func appleErrors() async {
        let service = StubService()
        let m = AuthModel(service: service) { _ in Issue.record("must not sign in") }
        await m.apple(.failure(ASAuthorizationError(.canceled)))
        #expect(m.error == nil, "closing the sheet is not an error")
        await m.apple(.failure(ASAuthorizationError(.failed)))
        #expect(m.error != nil)
        #expect(service.calls.withLock { $0 }.isEmpty)
        let taken = AppError.server(code: "email_taken", status: 409, detail: nil)
        service.failWith.withLock { $0 = taken }
        await m.apple(.success(credential))
        #expect(m.error?.contains("verif") == true)
        #expect(m.error != taken.message)
    }

    @Test func forgotThenReset() async {
        let service = StubService()
        let m = AuthModel(service: service) { _ in }
        m.path = [.forgot]
        m.email = "alice@example.com"
        await m.requestReset()
        #expect(m.path == [.forgot, .reset])
        m.code = "12345"
        await m.resetPassword()
        #expect(m.error != nil, "codes are 6 digits")
        m.code = "123456"
        m.newPassword = "a brand new password"
        await m.resetPassword()
        #expect(m.path.isEmpty)
        #expect(m.didResetPassword)
        #expect(m.identifier == "alice@example.com")
        #expect(service.calls.withLock { $0 } == ["forgot alice@example.com", "reset alice@example.com 123456"])
    }

    @Test func verifyEmail() async {
        let service = StubService()
        let v = VerifyEmailModel(service: service)
        v.code = "abc"
        await v.verify()
        #expect(v.error != nil)
        v.code = "654321"
        await v.verify()
        #expect(v.verified)
        await v.resend()
        #expect(v.codeSent)
    }
}
