import AchievementsFeature
import APIClient
import AssetCache
import AuthFeature
import ChatFeature
import CombatFeature
import Core
import DesignSystem
import Foundation
import FriendsFeature
import GameContent
import GameState
import LeaderboardFeature
import MarketFeature
import Observation
import OpenAPIRuntime
import ProfileFeature
import Realtime
import UIKit

/// Builds and owns the app's services and feature models (DI wiring, IOS §2). Features get
/// what they need from here; they never build services themselves.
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
    let privacyPolicy: URL?

    // Game state and feature models (reset on sign-out).
    let gameService: LiveGameService
    let store: GameStore
    let runner: ActionRunner
    let combat: CombatModel
    let achievements: AchievementsModel
    let leaderboard: LeaderboardModel
    let friends: FriendsModel
    let market: MarketModel
    let chat: ChatModel
    let profile: ProfileModel

    /// The signed-out flow's state; a fresh one after every sign-out (no leftover fields).
    private(set) var authModel: AuthModel!
    private(set) var socketConnected = false
    /// A short notice for big moments (level up, quest ready); cleared after a few seconds.
    private(set) var toast: EventLine?
    @ObservationIgnored private var eventsTask: Task<Void, Never>?
    @ObservationIgnored private var toastTask: Task<Void, Never>?

    init(environment: AppEnvironment, secrets: any SecretStore, privacyPolicy: URL? = nil, session: URLSession = .shared) {
        self.environment = environment
        self.privacyPolicy = privacyPolicy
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
        let realtime = RealtimeClient(
            baseURL: environment.webSocketBaseURL,
            ticket: { try await LiveAuthService.ticket(client: client) },
            connector: URLSessionSocketConnector(session: session)
        )
        self.realtime = realtime

        gameService = LiveGameService(client: client)
        store = GameStore(service: gameService)
        runner = ActionRunner(store: store, actions: gameService)
        let features = LiveFeatureServices(client: client)
        combat = CombatModel(service: features, runner: ActionRunner(store: store, actions: gameService))
        achievements = AchievementsModel(service: features)
        leaderboard = LeaderboardModel(service: features)
        friends = FriendsModel(service: features)
        market = MarketModel(service: features, store: store)
        chat = ChatModel(service: LiveChatService(client: client, realtime: realtime))
        profile = ProfileModel(service: features)

        content.loadCached()
        store.setNamer { [content] key in content.name(key) }
        // A producer whose every output is at its storage cap can't change anything (display
        // only; the server decides).
        store.setProducerIsFull { [content] inst, snap in
            guard let def = content.producer(equipment: inst.key, tier: Int(inst.tier)),
                  let cap = def.storageCap, !def.outputs.isEmpty
            else { return false }
            return def.outputs.allSatisfy { snap.qty($0.item) >= cap }
        }
        store.onEvents { [weak self] events in self?.gameEvents(events) }
        authModel = makeAuthModel()
        auth.onSignOut { [weak self] in self?.signedOut() }
        eventsTask = Task { [weak self, realtime] in
            for await event in realtime.events {
                await self?.handle(event)
            }
        }
    }

    static func live() -> AppDependencies {
        let environment: AppEnvironment
        let info = Bundle.main.infoDictionary ?? [:]
        do {
            environment = try AppEnvironment.load(from: info)
        } catch {
            // A build-configuration mistake, not a runtime condition.
            fatalError("Info.plist is missing a valid ICAPIBaseURL: \(error)")
        }
        let policy = (info["ICPrivacyPolicyURL"] as? String).flatMap { $0.isEmpty ? nil : URL(string: $0) }
            .flatMap { $0.scheme == "https" ? $0 : nil }
        let service = (Bundle.main.bundleIdentifier ?? "idlecrafter") + ".session"
        return AppDependencies(environment: environment, secrets: KeychainStore(service: service), privacyPolicy: policy)
    }

    var userID: String? {
        if case .signedIn(let id) = auth.state { id.uuidString.lowercased() } else { nil }
    }

    /// Launch, foreground, and right after signing in: content, state and the socket.
    func becameActive() async {
        auth.restore()
        guard case .signedIn = auth.state else { return }
        await realtime.start()
        async let c: Void = syncContent()
        async let s: Void = store.sync()
        _ = await (c, s)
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

    /// The account is gone on the server (its sessions too): forget it here.
    func accountDeleted() {
        auth.signOut()
    }

    private func makeAuthModel() -> AuthModel {
        AuthModel(service: authService) { [weak self] credentials in
            try self?.signIn(credentials)
        }
    }

    /// Wipes every user-data store (IOS §7). Icons and content aren't user data.
    private func signedOut() {
        authModel = makeAuthModel()
        socketConnected = false
        Task { await realtime.stop() }
        store.reset()
        runner.error = nil
        combat.reset()
        friends.reset()
        market.reset()
        chat.reset()
        leaderboard.reset()
        profile.reset()
        toast = nil
    }

    private func handle(_ event: RealtimeEvent) async {
        switch event {
        case .connected:
            socketConnected = true
            // Delivery is live-only: catch up on whatever happened while disconnected.
            await store.sync()
            if chat.loaded { await chat.reload() }
        case .disconnected:
            socketConnected = false
        case .message(let m):
            switch m.type {
            case "player.event":
                await store.handlePlayerEvent(seq: m.seq, data: m.data)
            case "chat.message":
                chat.received(m.data)
            case "chat.deleted":
                if let user = m.data["user_id"]?.stringValue { chat.deleted(userID: user) }
            case "chat.removed":
                if let id = m.data["id"]?.int64Value { chat.removed(id: id) }
            case "chat.mute":
                if let user = m.data["user_id"]?.stringValue {
                    await chat.muteChanged(userID: user, muted: m.data["muted"]?.boolValue ?? true)
                }
            case "error":
                chat.socketError(code: m.data["code"]?.stringValue ?? "", ref: m.ref)
            default:
                break
            }
        }
    }

    /// Side effects of game events: lists that live outside the state, and toasts.
    private func gameEvents(_ events: [GameEvent]) {
        if events.contains(where: \.isFriendNote), friends.loaded {
            Task { await friends.load() }
        }
        if events.contains(where: \.isMarketNote) {
            Task { await market.loadMine() }
        }
        if events.contains(where: { $0.type == "rank_changed" || $0.type == "level_up" }) {
            Task { await leaderboard.rankChanged() }
        }
        let big = GameEvent.lines(
            events.filter { ["level_up", "quest_ready", "achievement_unlocked"].contains($0.type) },
            name: content.name)
        if let line = big.first {
            toast = line
            toastTask?.cancel()
            toastTask = Task { [weak self] in
                try? await Task.sleep(for: .seconds(4))
                guard !Task.isCancelled else { return }
                self?.toast = nil
            }
        }
    }
}

/// `PixelIcon`'s resolver: key → icon URL (content) → image (asset cache).
struct ContentIcons: IconProvider {
    let content: ContentStore
    let assets: AssetCache

    @MainActor func cachedIcon(for key: String) -> UIImage? {
        content.resolvedIconURL(key).flatMap { assets.cachedImage(hash: AssetCache.hash(of: $0)) }
    }

    func icon(for key: String) async -> UIImage? {
        guard let url = await content.resolvedIconURL(key) else { return nil }
        return await assets.image(hash: AssetCache.hash(of: url), url: url)
    }

    @MainActor func label(for key: String) -> String { content.name(key) }
}
