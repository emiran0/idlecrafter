import APIClient
import AuthFeature
import Core
import Foundation
import GameContent
import OpenAPIRuntime

/// `AuthService` over the generated client. Every outcome the spec documents is mapped;
/// anything else becomes an `AppError`.
struct LiveAuthService: AuthService {
    let client: Client

    func login(identifier: String, password: String) async throws -> Credentials {
        let out = try await call { try await client.authLogin(body: .json(.init(identifier: identifier, password: password))) }
        switch out {
        case .ok(let r): return Credentials(try r.body.json)
        case .unauthorized(let r): throw AppError(try r.body.applicationProblemJson)
        // `account_suspended`: a ban (D47).
        case .forbidden(let r): throw AppError(try r.body.applicationProblemJson)
        case .tooManyRequests(let r): throw AppError(try r.body.applicationProblemJson)
        case .undocumented(let status, _): throw AppError.undocumented(status)
        }
    }

    func register(username: String, email: String, password: String) async throws -> Credentials {
        let out = try await call {
            try await client.authRegister(body: .json(.init(email: email, password: password, username: username)))
        }
        switch out {
        case .created(let r): return Credentials(try r.body.json)
        case .conflict(let r): throw AppError(try r.body.applicationProblemJson)
        case .unprocessableContent(let r): throw AppError(try r.body.applicationProblemJson)
        case .tooManyRequests(let r): throw AppError(try r.body.applicationProblemJson)
        case .undocumented(let status, _): throw AppError.undocumented(status)
        }
    }

    func signInWithApple(_ apple: AppleCredential, username: String?) async throws -> Credentials {
        let out = try await call {
            try await client.authApple(
                body: .json(.init(identityToken: apple.identityToken, nonce: apple.nonce, username: username)))
        }
        if case .ok(let r) = out { return Credentials(try r.body.json) }
        throw AppError(output: out)
    }

    func verifyEmail(code: String) async throws {
        let out = try await call { try await client.authVerifyEmail(body: .json(.init(code: code))) }
        switch out {
        case .noContent: return
        case .badRequest(let r): throw AppError(try r.body.applicationProblemJson)
        case .unauthorized(let r): throw AppError(try r.body.applicationProblemJson)
        case .undocumented(let status, _): throw AppError.undocumented(status)
        }
    }

    func resendVerification() async throws {
        let out = try await call { try await client.authResendVerification() }
        switch out {
        case .accepted: return
        case .conflict(let r): throw AppError(try r.body.applicationProblemJson)
        case .tooManyRequests(let r): throw AppError(try r.body.applicationProblemJson)
        case .undocumented(let status, _): throw AppError.undocumented(status)
        }
    }

    func forgotPassword(email: String) async throws {
        let out = try await call { try await client.authForgotPassword(body: .json(.init(email: email))) }
        switch out {
        case .accepted: return
        case .unprocessableContent(let r): throw AppError(try r.body.applicationProblemJson)
        case .tooManyRequests(let r): throw AppError(try r.body.applicationProblemJson)
        case .undocumented(let status, _): throw AppError.undocumented(status)
        }
    }

    func resetPassword(email: String, code: String, newPassword: String) async throws {
        let out = try await call {
            try await client.authResetPassword(body: .json(.init(code: code, email: email, newPassword: newPassword)))
        }
        switch out {
        case .noContent: return
        case .badRequest(let r): throw AppError(try r.body.applicationProblemJson)
        case .unprocessableContent(let r): throw AppError(try r.body.applicationProblemJson)
        case .tooManyRequests(let r): throw AppError(try r.body.applicationProblemJson)
        case .undocumented(let status, _): throw AppError.undocumented(status)
        }
    }

    /// For `AuthStore.refresher`: `rejected` only when the server refuses the token.
    static func refresh(client: Client, refreshToken: String) async throws -> Credentials {
        let out: Operations.AuthRefresh.Output
        do {
            out = try await client.authRefresh(body: .json(.init(refreshToken: refreshToken)))
        } catch {
            throw RefreshError.unavailable
        }
        switch out {
        case .ok(let r): return Credentials(try r.body.json)
        case .unauthorized: throw RefreshError.rejected
        default: throw RefreshError.unavailable
        }
    }

    static func ticket(client: Client) async throws -> String {
        switch try await client.realtimeTicket() {
        case .ok(let r): return try r.body.json.ticket
        case .unauthorized: throw AppError.unauthorized
        case .undocumented(let status, _): throw AppError.undocumented(status)
        }
    }

    static func me(client: Client) async throws -> Components.Schemas.Me {
        let out = try await call { try await client.accountMe() }
        switch out {
        case .ok(let r): return try r.body.json
        case .unauthorized: throw AppError.unauthorized
        case .undocumented(let status, _): throw AppError.undocumented(status)
        }
    }

    /// Network and transport failures as `AppError`.
    private func call<T>(_ body: () async throws -> T) async throws -> T {
        try await Self.call(body)
    }

    private static func call<T>(_ body: () async throws -> T) async throws -> T {
        do {
            return try await body()
        } catch {
            throw AppError(error)
        }
    }
}

enum LiveContentFetcher {
    static func fetch(client: Client, etag: String?) async throws -> ContentFetchResult {
        switch try await client.contentContent(headers: .init(ifNoneMatch: etag)) {
        case .ok(let r):
            let body = try r.body.json
            let data = try JSONEncoder().encode(body)
            return .bundle(data, etag: r.headers.eTag)
        case .notModified:
            return .notModified
        case .unauthorized:
            throw AppError.unauthorized
        case .undocumented(let status, _):
            throw AppError.undocumented(status)
        }
    }
}
