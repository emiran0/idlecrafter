import Foundation
import Security
import Synchronization
import Testing

import Core

private func creds(_ access: String, user: UUID = UUID(uuidString: "00000000-0000-0000-0000-000000000001")!)
    -> Credentials
{
    Credentials(
        userID: user, accessToken: access, refreshToken: "r-\(access)",
        accessExpiresAt: .now.addingTimeInterval(3600), refreshExpiresAt: .now.addingTimeInterval(86400))
}

@MainActor
struct AuthStoreTests {
    @Test func credentialsRoundTripThroughTheStore() throws {
        let store = InMemorySecretStore()
        let a = AuthStore(store: store)
        #expect(a.state == .signedOut)
        try a.signIn(creds("a1"))

        // A new process sees the same session.
        let b = AuthStore(store: store)
        #expect(b.state == .signedIn(userID: creds("a1").userID))
        #expect(b.currentCredentials?.accessToken == "a1")
        #expect(try store.read(AuthStore.account) != nil)
    }

    @Test func signOutWipesTheStoreAndRunsHandlers() throws {
        let store = InMemorySecretStore()
        let a = AuthStore(store: store)
        try a.signIn(creds("a1"))
        var cleared = 0
        a.onSignOut { cleared += 1 }
        a.signOut()
        #expect(a.state == .signedOut)
        #expect(try store.read(AuthStore.account) == nil)
        #expect(cleared == 1)
        a.signOut()
        #expect(cleared == 1, "handlers run once per session")
    }

    @Test func concurrentRefreshesRunOnce() async throws {
        let a = AuthStore(store: InMemorySecretStore())
        try a.signIn(creds("old"))
        let calls = Mutex(0)
        a.refresher = { token in
            #expect(token == "r-old")
            calls.withLock { $0 += 1 }
            try await Task.sleep(for: .milliseconds(50))
            return creds("new")
        }
        let tokens = try await withThrowingTaskGroup(of: String.self) { group in
            for _ in 0..<8 {
                group.addTask { try await a.refreshAccessToken(rejected: "old") }
            }
            var out: [String] = []
            for try await t in group { out.append(t) }
            return out
        }
        #expect(tokens == Array(repeating: "new", count: 8))
        #expect(calls.withLock { $0 } == 1)
        // A late caller holding the old token gets the new one without another refresh.
        #expect(try await a.refreshAccessToken(rejected: "old") == "new")
        #expect(calls.withLock { $0 } == 1)
    }

    @Test func rejectedRefreshSignsOut() async throws {
        let a = AuthStore(store: InMemorySecretStore())
        try a.signIn(creds("old"))
        a.refresher = { _ in throw RefreshError.rejected }
        await #expect(throws: AppError.unauthorized) {
            try await a.refreshAccessToken(rejected: "old")
        }
        #expect(a.state == .signedOut)
    }

    @Test func unavailableRefreshKeepsTheSession() async throws {
        let a = AuthStore(store: InMemorySecretStore())
        try a.signIn(creds("old"))
        a.refresher = { _ in throw RefreshError.unavailable }
        await #expect(throws: RefreshError.self) {
            try await a.refreshAccessToken(rejected: "old")
        }
        #expect(a.state != .signedOut)
    }

    @Test func aLockedKeychainKeepsTheSession() throws {
        final class Locked: SecretStore {
            let inner = InMemorySecretStore()
            let isLocked = Mutex(true)
            func read(_ a: String) throws -> Data? {
                if isLocked.withLock({ $0 }) { throw KeychainError(status: errSecInteractionNotAllowed) }
                return try inner.read(a)
            }
            func write(_ d: Data, for a: String) throws { try inner.write(d, for: a) }
            func delete(_ a: String) throws { try inner.delete(a) }
        }
        let store = Locked()
        try store.write(JSONEncoder().encode(creds("kept")), for: AuthStore.account)
        let a = AuthStore(store: store)
        #expect(a.state == .signedOut)
        store.isLocked.withLock { $0 = false }
        #expect(try store.read(AuthStore.account) != nil, "not deleted while locked")
        a.restore()
        #expect(a.currentCredentials?.accessToken == "kept")
    }

    @Test func corruptSessionIsDiscarded() throws {
        let store = InMemorySecretStore()
        try store.write(Data("garbage".utf8), for: AuthStore.account)
        let a = AuthStore(store: store)
        #expect(a.state == .signedOut)
        #expect(try store.read(AuthStore.account) == nil)
    }

    @Test func credentialsNeverPrintTokens() {
        let c = creds("secret-access")
        #expect(!String(describing: c).contains("secret"))
        #expect(!String(reflecting: c).contains("secret"))
    }
}

struct EnvironmentTests {
    @Test func loadsFromInfoPlist() throws {
        let env = try AppEnvironment.load(from: [
            AppEnvironment.apiBaseURLKey: "https://api.example.com",
            AppEnvironment.configurationKey: "Prod",
        ])
        #expect(env.apiBaseURL.absoluteString == "https://api.example.com")
        #expect(env.webSocketBaseURL.absoluteString == "wss://api.example.com")
        let local = try AppEnvironment.load(from: [AppEnvironment.apiBaseURLKey: "http://localhost:8080"])
        #expect(local.webSocketBaseURL.absoluteString == "ws://localhost:8080")
        #expect(throws: AppEnvironment.LoadError.missing(AppEnvironment.apiBaseURLKey)) {
            try AppEnvironment.load(from: [:])
        }
        #expect(throws: AppEnvironment.LoadError.invalidURL("ftp://x")) {
            try AppEnvironment.load(from: [AppEnvironment.apiBaseURLKey: "ftp://x"])
        }
    }

    @Test func jsonValueDecodes() throws {
        let v = try JSONDecoder().decode(
            JSONValue.self, from: Data(#"{"a":[1,true,"s",null],"seq":42}"#.utf8))
        #expect(v["seq"]?.int64Value == 42)
        #expect(v["a"]?.arrayValue?.count == 4)
        #expect(v["a"]?.arrayValue?[1].boolValue == true)
    }

    @Test func errorMessagesAreFriendly() {
        let e = AppError.server(code: "invalid_credentials", status: 401, detail: nil)
        #expect(e.code == "invalid_credentials")
        #expect(!e.message.isEmpty)
        #expect(AppError.server(code: "zzz", status: 400, detail: "raw").message == "raw")
        for code in ["account_suspended", "chat_muted", "market_frozen"] {
            let m = AppError.server(code: code, status: 403, detail: "until 2027-01-01T00:00:00Z").message
            #expect(!m.contains("until"), "sanction codes have their own message (\(code))")
        }
    }
}
