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
    public let gained: [String: Int64]
}

/// The latest settled state and what just happened (IOS §5). Every feature reads it; every
/// gameplay response goes through `apply`. No polling: it syncs at launch and foreground,
/// after mutations, on socket events, when a visible timer runs out, and while a production
/// screen is on screen, when production can next have moved (at most every
/// `productionFloor`, D49).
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
    public private(set) var production = ProductionBatch(id: 0, gained: [:])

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
    /// Local time the last state arrived.
    @ObservationIgnored private var lastStateAt: Date?
    /// Recently applied event batches (with the local time they arrived): the server echoes
    /// our own requests' events over the socket, and those need no second fetch. They expire
    /// after `echoWindow`, so a later, identical batch from elsewhere is never mistaken for one.
    @ObservationIgnored private var appliedBatches: [(at: Date, events: [JSONValue])] = []
    /// Tells which enabled producers can't produce (storage full), so they don't drive syncs.
    @ObservationIgnored private var producerIsFull: @MainActor (InstanceView, PlayerSnapshot) -> Bool = { _, _ in false }
    /// After a failed sync while production is watched: retry this much later.
    public static let retryDelay: TimeInterval = 15
    public static let echoWindow: TimeInterval = 10

    public static let recentLimit = 30
    /// Minimum time between production-driven syncs (D49).
    public static let productionFloor: TimeInterval = 10

    public init(service: any StateService) {
        self.service = service
    }

    /// Producers at their storage cap (the app passes a content check, display-only).
    public func setProducerIsFull(_ full: @escaping @MainActor (InstanceView, PlayerSnapshot) -> Bool) {
        producerIsFull = full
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
        isSyncing = true
        defer { isSyncing = false }
        do {
            let response = try await service.state()
            guard started == generation else { return }
            apply(response)
            syncError = nil
        } catch {
            guard started == generation else { return }
            syncError = AppError(error)
            Log.network.info("state sync failed")
            // Keep live screens alive through a blip: try again a bit later.
            if productionWatchers > 0, active { scheduleRetry() }
        }
    }

    /// A gameplay response: the fresh state and the request's events.
    public func apply(_ response: GameResponse, at: Date = Date()) {
        apply(state: response.state, events: GameEvent.decode(response.events, at: at), at: at)
    }

    public func apply(state: StateView, events: [GameEvent], at: Date = Date()) {
        // An older response finishing late must not roll the state back.
        if let current = snapshot?.raw, state.settledAt < current.settledAt { return }
        snapshot = PlayerSnapshot(state, receivedAt: at)
        lastStateAt = at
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
        guard active, let snap = snapshot else { return nil }
        let serverNow = snap.serverNow(now)
        var delays: [TimeInterval] = []
        if let d = snap.nextDeadline, d > serverNow {
            delays.append(max(d.timeIntervalSince(serverNow), 1) + 0.5)
        }
        if productionWatchers > 0, let d = snap.nextProductionChange(skipping: { producerIsFull($0, snap) }) {
            let due = max(d.timeIntervalSince(serverNow), 0) + 0.5
            let sinceLast = lastStateAt.map { now.timeIntervalSince($0) } ?? Self.productionFloor
            delays.append(max(due, Self.productionFloor - sinceLast, 1))
        }
        return delays.min()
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
        lastStateAt = nil
    }

    private func publish(_ events: [GameEvent]) {
        guard !events.isEmpty else { return }
        let lines = GameEvent.lines(events, name: namer)
        recent = Array((lines + recent).prefix(Self.recentLimit))
        let gained = events.filter { $0.type == "item_produced" }
            .reduce(into: [String: Int64]()) { sum, e in sum[e.string("item") ?? "", default: 0] += e.int("qty") }
        if !gained.isEmpty { production = ProductionBatch(id: production.id + 1, gained: gained) }
        for l in listeners { l(events) }
    }

    /// One sync when the next visible timer ends (a craft finishing, a buff running out) or,
    /// while production is on screen, when it can next have moved, so screens catch up without
    /// polling.
    private func scheduleRetry() {
        timer?.cancel()
        timer = Task { [weak self] in
            try? await Task.sleep(for: .seconds(Self.retryDelay))
            guard !Task.isCancelled else { return }
            await self?.sync()
        }
    }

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
/// syncs when production can next have moved (D49).
private struct WatchesProduction: ViewModifier {
    @Environment(GameStore.self) private var store

    func body(content: Content) -> some View {
        content
            .onAppear { store.watchProduction(true) }
            .onDisappear { store.watchProduction(false) }
    }
}

/// "+n" rising off an item when producers made some.
private struct ProducedPop: ViewModifier {
    let item: String
    @Environment(GameStore.self) private var store

    func body(content: Content) -> some View {
        content.gainPop(store.production.gained[item] ?? 0, trigger: store.production.id)
    }
}

extension View {
    public func producedPop(_ item: String) -> some View { modifier(ProducedPop(item: item)) }

    public func watchesProduction() -> some View {
        modifier(WatchesProduction())
    }
}
