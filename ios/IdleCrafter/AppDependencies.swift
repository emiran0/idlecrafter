import APIClient
import AssetCache
import AuthFeature
import Core
import DesignSystem
import Foundation
import GameContent
import Observation
import OpenAPIRuntime
import Realtime
import UIKit

/// Builds and owns the app's services (DI wiring, IOS §2). Features get what they need from
/// here; they never build services themselves.
@MainActor
@Observable
final class AppDependencies {
    let environment: AppEnvironment
    let auth: AuthStore
    let client: Client
    let content: ContentStore
    let assets: AssetCache
    let realtime: RealtimeClient
    let authService: LiveAuthService
    let icons: ContentIcons
    /// The signed-out flow's state; a fresh one after every sign-out (no leftover fields).
    private(set) var authModel: AuthModel!
    private(set) var socketConnected = false
    @ObservationIgnored private var eventsTask: Task<Void, Never>?

    init(environment: AppEnvironment, secrets: any SecretStore, session: URLSession = .shared) {
        self.environment = environment
        let auth = AuthStore(store: secrets)
        let client = APIFactory.client(environment: environment, tokens: auth, session: session)
        self.auth = auth
        self.client = client
        authService = LiveAuthService(client: client)

        // `auth_refresh` is a public operation: the auth middleware never recurses into it.
        auth.refresher = { refreshToken in
            try await LiveAuthService.refresh(client: client, refreshToken: refreshToken)
        }

        let caches = URL.cachesDirectory
        content = ContentStore(directory: caches.appending(path: "content")) { etag in
            try await LiveContentFetcher.fetch(client: client, etag: etag)
        }
        assets = AssetCache(
            directory: caches.appending(path: "icons"), loader: URLSessionDataLoader(session: session)
        ) { hash in
            Bundle.main.url(forResource: hash, withExtension: "png")
        }
        icons = ContentIcons(content: content, assets: assets)
        realtime = RealtimeClient(
            baseURL: environment.webSocketBaseURL,
            ticket: { try await LiveAuthService.ticket(client: client) },
            connector: URLSessionSocketConnector(session: session)
        )

        content.loadCached()
        authModel = makeAuthModel()
        auth.onSignOut { [weak self] in self?.signedOut() }
        eventsTask = Task { [weak self, realtime] in
            for await event in realtime.events {
                self?.handle(event)
            }
        }
    }

    static func live() -> AppDependencies {
        let environment: AppEnvironment
        do {
            environment = try AppEnvironment.load(from: Bundle.main.infoDictionary ?? [:])
        } catch {
            // A build-configuration mistake, not a runtime condition.
            fatalError("Info.plist is missing a valid ICAPIBaseURL: \(error)")
        }
        let service = (Bundle.main.bundleIdentifier ?? "idlecrafter") + ".session"
        return AppDependencies(environment: environment, secrets: KeychainStore(service: service))
    }

    /// Launch, foreground, and right after signing in.
    func becameActive() async {
        auth.restore()
        guard case .signedIn = auth.state else { return }
        await realtime.start()
        await syncContent()
    }

    func signIn(_ credentials: Credentials) throws {
        try auth.signIn(credentials)
        Task { await becameActive() }
    }

    func syncContent() async {
        do {
            if try await content.refresh() {
                let icons = content.iconsByHash
                await assets.prefetch(icons)
                await assets.evict(keeping: Set(icons.keys))
            }
        } catch {
            Log.content.error("content refresh failed")
        }
    }

    /// Ends the session on the server (best effort), then everywhere on this device.
    func logOut(everywhere: Bool) async {
        do {
            if everywhere {
                _ = try await client.authLogoutAll()
            } else {
                _ = try await client.authLogout()
            }
        } catch {
            Log.auth.info("server logout failed; signing out locally")
        }
        auth.signOut()
    }

    private func makeAuthModel() -> AuthModel {
        AuthModel(service: authService) { [weak self] credentials in
            try self?.signIn(credentials)
        }
    }

    private func signedOut() {
        authModel = makeAuthModel()
        socketConnected = false
        Task { await realtime.stop() }
        // User data caches are cleared here as features add them. Icons and content aren't
        // user data (IOS §7).
    }

    private func handle(_ event: RealtimeEvent) {
        switch event {
        case .connected: socketConnected = true
        case .disconnected: socketConnected = false
        case .message: break  // Phase 10: GameStore, chat
        }
    }
}

/// `PixelIcon`'s resolver: key → icon URL (content) → image (asset cache).
struct ContentIcons: IconProvider {
    let content: ContentStore
    let assets: AssetCache

    @MainActor func cachedIcon(for key: String) -> UIImage? {
        content.iconURL(key).flatMap { assets.cachedImage(hash: AssetCache.hash(of: $0)) }
    }

    func icon(for key: String) async -> UIImage? {
        guard let url = await content.iconURL(key) else { return nil }
        return await assets.image(hash: AssetCache.hash(of: url), url: url)
    }

    @MainActor func label(for key: String) -> String { content.name(key) }
}
