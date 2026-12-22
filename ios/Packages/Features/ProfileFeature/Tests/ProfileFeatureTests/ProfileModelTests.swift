import AuthenticationServices
import Core
import Foundation
import Synchronization
import Testing

import ProfileFeature

private final class Stub: ProfileService {
    let proofs = Mutex<[DeletionProof]>([])
    let failDelete: Bool
    let apple: Bool
    init(failDelete: Bool = false, apple: Bool = false) {
        self.failDelete = failDelete
        self.apple = apple
    }

    func me() async throws -> Me {
        let d = JSONDecoder()
        d.dateDecodingStrategy = .iso8601
        return try d.decode(Me.self, from: Data(#"{"id":"u","username":"amy","email":"a@b.co","email_verified":false,"has_password":\#(!apple),"apple_connected":\#(apple),"created_at":"2027-01-01T00:00:00Z"}"#.utf8))
    }
    func changePassword(current: String, new: String) async throws -> Credentials {
        Credentials(userID: UUID(), accessToken: "a", refreshToken: "r", accessExpiresAt: .now, refreshExpiresAt: .now)
    }
    func deleteAccount(_ proof: DeletionProof) async throws {
        if failDelete { throw AppError.server(code: "wrong_password", status: 403, detail: nil) }
        proofs.withLock { $0.append(proof) }
    }
}

@MainActor
struct ProfileModelTests {
    @Test func passwordRules() async {
        let model = ProfileModel(service: Stub())
        model.currentPassword = "old-password"
        model.newPassword = "short"
        #expect(!model.canChangePassword)
        model.newPassword = "old-password"
        #expect(!model.canChangePassword, "must differ")
        model.newPassword = "a-new-long-password"
        #expect(await model.changePassword() != nil)
        #expect(model.currentPassword.isEmpty && model.newPassword.isEmpty)
    }

    private struct NoApple: Error {}

    @Test func deleteNeedsThePassword() async {
        let stub = Stub()
        let model = ProfileModel(service: stub)
        await model.load()
        #expect(!model.canDelete)
        model.deletePassword = "pw"
        #expect(await model.deleteAccount(apple: { throw NoApple() }))
        #expect(stub.proofs.withLock { $0 } == [.password("pw")])

        let failing = ProfileModel(service: Stub(failDelete: true))
        await failing.load()
        failing.deletePassword = "bad"
        #expect(!(await failing.deleteAccount(apple: { throw NoApple() })))
        #expect(failing.error == "That password is wrong.")
    }

    @Test func appleAccountsConfirmWithApple() async {
        let stub = Stub(apple: true)
        let model = ProfileModel(service: stub)
        await model.load()
        #expect(model.canDelete)
        #expect(!(await model.deleteAccount(apple: { throw ASAuthorizationError(.canceled) })))
        #expect(model.error == nil, "closing the sheet is not an error")
        #expect(stub.proofs.withLock { $0 }.isEmpty)
        let c = AppleCredential(identityToken: "t", nonce: "n", authorizationCode: "c")
        #expect(await model.deleteAccount(apple: { c }))
        #expect(stub.proofs.withLock { $0 } == [.apple(c)])
    }
}
