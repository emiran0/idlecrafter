import Foundation
import Observation

/// Supplies and renews the bearer token for API calls (used by `APIClient`'s auth middleware).
public protocol TokenProvider: Sendable {
    func accessToken() async -> String?
    /// A call was rejected with `rejected`: returns a fresh token, refreshing at most once no
    /// matter how many calls ask at the same time.
    func refreshAccessToken(rejected: String) async throws -> String
    /// A call still got 401 with a fresh token: the session is over.
    func sessionExpired() async
}

/// Why a refresh failed.
public enum RefreshError: Error, Sendable {
    /// The server refused the refresh token (`refresh_invalid`, `refresh_reused`): sign out.
    case rejected
    /// Network or server trouble: keep the session and let the caller retry later.
    case unavailable
}

/// The signed-in session. Tokens live only in the Keychain (`SecretStore`), never in
/// `UserDefaults`, files or logs (IOS §7).
@MainActor
@Observable
public final class AuthStore: TokenProvider {
    public enum State: Equatable, Sendable {
        case signedOut
        case signedIn(userID: UUID)
    }

    public private(set) var state: State = .signedOut

    /// Swaps a refresh token for new credentials. Set by the app (it owns the API client).
    @ObservationIgnored public var refresher: (@Sendable (String) async throws -> Credentials)?

    @ObservationIgnored private let store: any SecretStore
    @ObservationIgnored private var credentials: Credentials?
    @ObservationIgnored private var refreshTask: Task<Credentials, any Error>?
    @ObservationIgnored private var signOutHandlers: [@MainActor () -> Void] = []

    package static let account = "session"

    public init(store: any SecretStore) {
        self.store = store
        restore()
    }

    /// Loads the stored session. The Keychain can be locked (an app prewarmed before the first
    /// unlock after a reboot): then the session stays stored and the next call (scene active)
    /// tries again. Only an unreadable payload is deleted.
    public func restore() {
        guard credentials == nil else { return }
        let data: Data?
        do {
            data = try store.read(Self.account)
        } catch {
            Log.auth.info("keychain not readable yet; will retry")
            return
        }
        guard let data else { return }
        do {
            let c = try JSONDecoder().decode(Credentials.self, from: data)
            credentials = c
            state = .signedIn(userID: c.userID)
        } catch {
            Log.auth.error("stored session corrupt; discarding")
            try? store.delete(Self.account)
        }
    }

    public var currentCredentials: Credentials? { credentials }

    public func signIn(_ c: Credentials) throws {
        try save(c)
        state = .signedIn(userID: c.userID)
        Log.auth.info("signed in")
    }

    /// Forgets the session everywhere on this device and runs the sign-out handlers (which
    /// clear user-data caches and stop the socket).
    public func signOut() {
        refreshTask?.cancel()
        refreshTask = nil
        credentials = nil
        do {
            try store.delete(Self.account)
        } catch {
            Log.auth.error("keychain delete failed")
        }
        guard state != .signedOut else { return }
        state = .signedOut
        Log.auth.info("signed out")
        for h in signOutHandlers { h() }
    }

    public func onSignOut(_ handler: @escaping @MainActor () -> Void) {
        signOutHandlers.append(handler)
    }

    // MARK: TokenProvider

    public func accessToken() async -> String? {
        credentials?.accessToken
    }

    public func refreshAccessToken(rejected: String) async throws -> String {
        guard let current = credentials else { throw AppError.unauthorized }
        // Someone already refreshed since this call was sent.
        if current.accessToken != rejected { return current.accessToken }
        if let running = refreshTask {
            do {
                return try await running.value.accessToken
            } catch RefreshError.rejected {
                throw AppError.unauthorized
            }
        }
        guard let refresher else { throw AppError.unauthorized }
        let token = current.refreshToken
        let task = Task { try await refresher(token) }
        refreshTask = task
        do {
            let fresh = try await task.value
            refreshTask = nil
            // Signed out (or signed in as someone else) meanwhile: don't overwrite that session.
            guard credentials?.refreshToken == token else { throw AppError.unauthorized }
            try save(fresh)
            return fresh.accessToken
        } catch RefreshError.rejected {
            refreshTask = nil
            signOut()
            throw AppError.unauthorized
        } catch {
            refreshTask = nil
            throw error
        }
    }

    public func sessionExpired() async {
        signOut()
    }

    private func save(_ c: Credentials) throws {
        let data = try JSONEncoder().encode(c)
        try store.write(data, for: Self.account)
        credentials = c
    }
}
