import Core
import Foundation
import Synchronization
import Testing

import ProfileFeature

private final class Stub: ProfileService {
    let deletes = Mutex(0)
    let failDelete: Bool
    init(failDelete: Bool = false) { self.failDelete = failDelete }

    func me() async throws -> Me {
        let d = JSONDecoder()
        d.dateDecodingStrategy = .iso8601
        return try d.decode(Me.self, from: Data(#"{"id":"u","username":"amy","email":"a@b.co","email_verified":false,"created_at":"2027-01-01T00:00:00Z"}"#.utf8))
    }
    func changePassword(current: String, new: String) async throws -> Credentials {
        Credentials(userID: UUID(), accessToken: "a", refreshToken: "r", accessExpiresAt: .now, refreshExpiresAt: .now)
    }
    func deleteAccount(password: String) async throws {
        if failDelete { throw AppError.server(code: "wrong_password", status: 403, detail: nil) }
        deletes.withLock { $0 += 1 }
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

    @Test func deleteNeedsThePassword() async {
        let stub = Stub()
        let model = ProfileModel(service: stub)
        #expect(!(await model.deleteAccount()))
        model.deletePassword = "pw"
        #expect(await model.deleteAccount())
        #expect(stub.deletes.withLock { $0 } == 1)

        let failing = ProfileModel(service: Stub(failDelete: true))
        failing.deletePassword = "bad"
        #expect(!(await failing.deleteAccount()))
        #expect(failing.error == "That password is wrong.")
    }
}
