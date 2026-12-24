import APIClient
import Core
import DesignSystem
import Foundation
import Observation
import SwiftUI

/// `GET /v1/me/state`. The app implements it over the generated client.
public protocol StateService: Sendable {
    func state() async throws -> GameResponse
}

/// Items producers made between two syncs; `id` goes up with each batch.
public struct ProductionBatch: Sendable, Equatable {
    public let id: Int
    /// Producer instance → item → quantity.
    public let made: [Int64: [String: Int64]]

    /// What these producers made together, the most first.
    public func gained(by pieces: Set<Int64>) -> [(key: String, qty: Int64)] {
        var sum: [String: Int64] = [:]
        for p in pieces { sum.merge(made[p] ?? [:], uniquingKeysWith: +) }
        return sum.sorted { ($1.value, $0.key) < ($0.value, $1.key) }.map { (key: $0.key, qty: $0.value) }
    }
}

/// The latest settled state and what just happened (IOS §5). Every feature reads it; every
/// gameplay response goes through `apply`. No polling: it syncs at launch and foreground,
/// after mutations, on socket events, when a visible timer runs out, and while a production
/// screen is on screen, when production can next have moved (at most every
/// `productionFloor`, D49, D60). One timer serves every producer, craft and buff.
@MainActor
@Observable
public final class GameStore {
    public private(set) var snapshot: PlayerSnapshot?
    /// Notable lines, newest first (Home's "recent events").
    public private(set) var recent: [EventLine] = []
    /// The last sync's error, cleared by the next success.
    public private(set) var syncError: AppError?
    public private(set) var isSyncing = false
    /// What the latest sync brought in from producers, for the "+n" pops.
    public private(set) var production = ProductionBatch(id: 0, made: [:])

    @ObservationIgnored private let service: any StateService
    @ObservationIgnored private var seen: [Int64] = []
    @ObservationIgnored private var listeners: [@MainActor ([GameEvent]) -> Void] = []
    @ObservationIgnored private var namer: @MainActor (String) -> String = { $0 }
    @ObservationIgnored private var timer: Task<Void, Never>?
    @ObservationIgnored private var syncTask: Task<Void, Never>?
    /// Bumped by `reset()`: a request started for the previous session is ignored.
    @ObservationIgnored private var generation = 0
    /// Screens showing production right now (Home, Skills).
    @ObservationIgnored private var productionWatchers = 0
    /// The app is in the foreground: timers only run then.
    @ObservationIgnored private var active = true
    /// Local time the last request for the state started, or a gameplay response arrived.
    @ObservationIgnored private var lastRequestAt: Date?
    /// Local time the last sync failed, until the server answers anything.
    @ObservationIgnored private var failedAt: Date?
    /// Recently applied event batches (with the local time they arrived): the server echoes
    /// our own requests' events over the socket, and those need no second fetch. They expire
    /// after `echoWindow`, so a later, identical batch from elsewhere is never mistaken for one.
    @ObservationIgnored private var appliedBatches: [(at: Date, events: [JSONValue])] = []
    /// Tells which enabled producers can't produce (storage full, nothing to use), so they don't
    /// drive syncs.
    @ObservationIgnored private var producerIsStuck: @MainActor (InstanceView, PlayerSnapshot) -> Bool = { _, _ in false }
    /// After a failed sync, wait at least this long before the next automatic one.
    public static let retryDelay: TimeInterval = 15
    public static let echoWindow: TimeInterval = 10

    public static let recentLimit = 30
    /// The skill whose page is on screen: only its items are heard (DESIGN_UI §7).
    @ObservationIgnored public fileprivate(set) var openSkill: String?
    /// Minimum time between production-driven syncs, however many producers run (D60).
    public static let productionFloor: TimeInterval = 5
    /// How much earlier than the floor a sync may run, so timer jitter never makes it miss the
    /// roll it is meant for.
    package static let floorSlack: TimeInterval = 0.25
    /// Minimum time between any two automatic syncs (D60).
    public static let syncGap: TimeInterval = 2
    /// Ask this long after something was due, so the server has settled it.
    private static let margin: TimeInterval = 0.5

    public init(service: any StateService) {
        self.service = service
    }

    /// Producers that can't make anything now (the app passes a content check, display-only).
    public func setProducerIsStuck(_ stuck: @escaping @MainActor (InstanceView, PlayerSnapshot) -> Bool) {
        producerIsStuck = stuck
    }

    /// Display names for event lines (the app passes `ContentStore.name`).
    public func setNamer(_ name: @escaping @MainActor (String) -> String) {
        namer = name
    }

    /// Called with every batch of events (gameplay responses and socket notes), for toasts and
    /// for features that refresh their own lists (friends, market).
    public func onEvents(_ listener: @escaping @MainActor ([GameEvent]) -> Void) {
        listeners.append(listener)
    }

    /// Fetches the settled state. Concurrent calls share one request.
    public func sync() async {
        if let running = syncTask {
            await running.value
            return
        }
        let task = Task { await self.fetch() }
        syncTask = task
        await task.value
        if syncTask == task { syncTask = nil }
    }

    private func fetch() async {
        let started = generation
        let requestedAt = Date()
        lastRequestAt = requestedAt
        isSyncing = true
        defer { isSyncing = false }
        do {
            let response = try await service.state()
            guard started == generation else { return }
            let at = Date()
            apply(
                state: response.state, events: GameEvent.decode(response.events, at: at), at: at,
                requestedAt: requestedAt)
            syncError = nil
        } catch {
            guard started == generation else { return }
            syncError = AppError(error)
            Log.network.info("state sync failed")
            // Keep live screens and ended timers alive through a blip: try again a bit later.
            failedAt = Date()
            scheduleResync()
        }
    }

    /// A gameplay response: the fresh state and the request's events.
    public func apply(_ response: GameResponse, at: Date = Date()) {
        apply(state: response.state, events: GameEvent.decode(response.events, at: at), at: at)
    }

    /// `requestedAt`: when the sync that brought it started, so slow requests don't push the
    /// next one past a roll.
    public func apply(state: StateView, events: [GameEvent], at: Date = Date(), requestedAt: Date? = nil) {
        // Any answer means the server is reachable again: back to the normal rhythm.
        failedAt = nil
        // An older response finishing late must not roll the state back.
        if let current = snapshot?.raw, state.settledAt < current.settledAt { return }
        snapshot = PlayerSnapshot(state, receivedAt: at)
        lastRequestAt = requestedAt ?? at
        if !events.isEmpty {
            appliedBatches.removeAll { at.timeIntervalSince($0.at) > Self.echoWindow }
            appliedBatches.append((at, events.map(\.fields)))
            if appliedBatches.count > 16 { appliedBatches.removeFirst() }
        }
        publish(events)
        scheduleResync()
    }

    /// A screen that shows production appeared (`true`) or went away (`false`).
    public func watchProduction(_ on: Bool) {
        productionWatchers = max(productionWatchers + (on ? 1 : -1), 0)
        scheduleResync()
    }

    /// Foreground (`true`) or background (`false`): no timers run in the background.
    public func setActive(_ on: Bool) {
        active = on
        scheduleResync()
    }

    /// Seconds from local time `now` until the next sync should run, or `nil` for none.
    package func resyncDelay(now: Date = Date()) -> TimeInterval? {
        guard active else { return nil }
        func since(_ date: Date?) -> TimeInterval { date.map { max(now.timeIntervalSince($0), 0) } ?? .infinity }
        var delays: [TimeInterval] = []
        if let snap = snapshot {
            let serverNow = snap.serverNow(now)
            let sinceLast = since(lastRequestAt)
            func wait(until due: Date, gap: TimeInterval) -> TimeInterval {
                max(max(due.timeIntervalSince(serverNow), 0) + Self.margin, gap - sinceLast)
            }
            if let d = snap.nextDeadline { delays.append(wait(until: d, gap: Self.syncGap)) }
            if productionWatchers > 0, let d = snap.nextProductionChange(skipping: { producerIsStuck($0, snap) }) {
                delays.append(wait(until: d, gap: Self.productionFloor - Self.floorSlack))
            }
        }
        guard failedAt != nil else { return delays.min() }
        let retry = max(Self.retryDelay - since(failedAt), Self.margin)
        // A watched screen that has nothing due (or no state yet) still wants the failed sync.
        if productionWatchers > 0 { delays.append(retry) }
        return delays.min().map { max($0, retry) }
    }

    /// A `player.event` socket frame. Repeated `seq`s are dropped (delivery is at least once);
    /// anything else triggers a sync.
    public func handlePlayerEvent(seq: Int64?, data: JSONValue) async {
        if let seq {
            guard !seen.contains(seq) else { return }
            seen.append(seq)
            if seen.count > 256 { seen.removeFirst(seen.count - 256) }
        }
        // Gameplay `{ events }` echo what this device already applied from the response (or
        // what another device did); the sync below brings the state. Only notes from other
        // players (friends, market) are news here.
        if data["events"] == nil, let note = GameEvent(data) {
            publish([note])
        }
        // Our own request's events coming back: the state they belong to is already here.
        if let batch = data["events"]?.arrayValue, !batch.isEmpty {
            let now = Date()
            appliedBatches.removeAll { now.timeIntervalSince($0.at) > Self.echoWindow }
            let fields = batch.compactMap { GameEvent($0)?.fields }
            if let i = appliedBatches.firstIndex(where: { $0.events == fields }) {
                appliedBatches.remove(at: i)
                return
            }
        }
        await sync()
    }

    /// Sign-out: forget everything about this player.
    public func reset() {
        generation += 1
        syncTask?.cancel()
        syncTask = nil
        timer?.cancel()
        timer = nil
        snapshot = nil
        recent = []
        syncError = nil
        seen = []
        appliedBatches = []
        lastRequestAt = nil
        failedAt = nil
    }

    private func publish(_ events: [GameEvent]) {
        guard !events.isEmpty else { return }
        let lines = GameEvent.lines(events, name: namer)
        recent = Array((lines + recent).prefix(Self.recentLimit))
        let made = events.filter { $0.type == "item_produced" }
            .reduce(into: [Int64: [String: Int64]]()) { sum, e in
                sum[e.int("instance"), default: [:]][e.string("item") ?? "", default: 0] += e.int("qty")
            }
        if !made.isEmpty { production = ProductionBatch(id: production.id + 1, made: made) }
        for l in listeners { l(events) }
    }

    /// One sync when the next visible timer ends (a craft finishing, a buff running out) or,
    /// while production is on screen, when it can next have moved, so screens catch up without
    /// polling.
    private func scheduleResync() {
        timer?.cancel()
        timer = nil
        guard let wait = resyncDelay() else { return }
        timer = Task { [weak self] in
            try? await Task.sleep(for: .seconds(wait))
            guard !Task.isCancelled else { return }
            await self?.sync()
        }
    }
}

/// Marks a screen that shows production (Home, Skills): while it is on screen the store also
/// syncs when production can next have moved (D49, D60).
private struct WatchesProduction: ViewModifier {
    @Environment(GameStore.self) private var store

    func body(content: Content) -> some View {
        content
            .onAppear { store.watchProduction(true) }
            .onDisappear { store.watchProduction(false) }
    }
}

private struct HearsSkill: ViewModifier {
    let category: String
    @Environment(GameStore.self) private var store

    func body(content: Content) -> some View {
        content
            .onAppear { store.openSkill = category }
            // A page can be reused for another skill without appearing again.
            .onChange(of: category) { old, new in if store.openSkill == old { store.openSkill = new } }
            .onDisappear { if store.openSkill == category { store.openSkill = nil } }
    }
}

extension View {
    /// Marks a skill's page: what its stations make is heard while the page is on screen.
    public func hearsSkill(_ category: String) -> some View { modifier(HearsSkill(category: category)) }

    public func watchesProduction() -> some View {
        modifier(WatchesProduction())
    }
}
