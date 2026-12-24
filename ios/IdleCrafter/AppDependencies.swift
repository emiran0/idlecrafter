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
    /// Big moments (level up, quest ready, achievement) waiting for their plaque.
    private(set) var moments: [Moment] = []
    @ObservationIgnored private var eventsTask: Task<Void, Never>?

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
        // A producer that can't make anything can't change anything (display only; the server
        // decides).
        store.setProducerIsStuck { [content] inst, snap in
            switch Producers.status(inst, snapshot: snap, content: content, now: snap.serverNow()) {
            case .full, .missing: true
            case .beingCrafted, .off, .working: false
            }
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
        moments = []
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
            Task { await market.changedElsewhere() }
        }
        if events.contains(where: { $0.type == "rank_changed" || $0.type == "level_up" }) {
            Task { await leaderboard.rankChanged() }
        }
        // A quest claimed while its plaque waited behind a sheet needs no plaque any more.
        let claimed = Set(events.filter { $0.type == "quest_completed" }.compactMap { $0.string("quest") })
        moments.removeAll { $0.quest.map(claimed.contains) ?? false }
        // A long absence can bring a pile of these: the first few say enough.
        moments = Array((moments + events.compactMap { Moment($0, content: content) }).prefix(4))
        let cue = Self.cue(for: events) { [store, content] e in
            guard let open = store.openSkill,
                  let inst = store.snapshot?.instance(e.int("station"))
            else { return false }
            return content.skillOf(equipment: inst.key, tier: Int(inst.tier)) == open
        }
        if !combat.isReplaying, let cue { Feedback.shared.play(cue, audible: Self.isAudible(cue)) }
    }

    func dismiss(_ m: Moment) {
        moments.removeAll { $0.id == m.id }
    }

    /// The one sound for a batch of events, the most telling first. Plaques, crafting and
    /// battles play their own. `hears`: whether an item made by this event's station is
    /// felt (only on its skill's page, DESIGN_UI §7). Producers give no cue (D65).
    static func cue(for events: [GameEvent], hears: (GameEvent) -> Bool) -> Feedback.Cue? {
        let types = Set(events.filter { $0.type != "item_crafted" || hears($0) }.map(\.type))
        let order: [(String, Feedback.Cue)] = [
            ("quest_completed", .claim), ("equipment_upgraded", .upgrade), ("item_sold", .coin),
            ("market_sold", .coin), ("item_crafted", .hammer),
        ]
        return order.first { types.contains($0.0) }?.1
    }

    /// A station's finished items are felt, not heard: they arrive every few seconds, together
    /// with what the producers made.
    static func isAudible(_ cue: Feedback.Cue) -> Bool { cue != .hammer }
}

/// Something worth a plaque.
struct Moment: Identifiable, Equatable {
    let id = UUID()
    let title: String
    let detail: String
    let icon: String?
    let cue: Feedback.Cue
    /// The quest that is ready to claim; tapping the plaque opens Quests.
    let quest: String?

    static func == (a: Moment, b: Moment) -> Bool { a.id == b.id }

    @MainActor
    init?(_ e: GameEvent, content: ContentStore) {
        switch e.type {
        case "level_up":
            let c = e.string("category") ?? ""
            title = String(localized: "Level up!")
            detail = String(localized: "\(content.name(c)) level \(e.int("level"))")
            icon = content.iconKey(c)
            (cue, quest) = (.levelUp, nil)
        case "quest_ready":
            title = String(localized: "Quest complete")
            quest = e.string("quest") ?? ""
            detail = content.name(quest ?? "")
            icon = nil
            cue = .quest
        case "achievement_unlocked":
            let a = e.string("achievement") ?? ""
            title = String(localized: "Achievement")
            detail = String(localized: "\(content.name(a)), tier \(e.int("tier"))")
            icon = content.iconKey(a)
            (cue, quest) = (.quest, nil)
        default:
            return nil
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
