import APIClient
import Core
import Foundation
import Observation

/// `GET /v1/me/state`. The app implements it over the generated client.
public protocol StateService: Sendable {
    func state() async throws -> GameResponse
}

/// The latest settled state and what just happened (IOS §5). Every feature reads it; every
/// gameplay response goes through `apply`. No polling: it syncs at launch and foreground,
/// after mutations, on socket events, and once when a visible timer runs out.
@MainActor
@Observable
public final class GameStore {
    public private(set) var snapshot: PlayerSnapshot?
    /// Notable lines, newest first (Home's "recent events").
    public private(set) var recent: [EventLine] = []
    /// The last sync's error, cleared by the next success.
    public private(set) var syncError: AppError?
    public private(set) var isSyncing = false

    @ObservationIgnored private let service: any StateService
    @ObservationIgnored private var seen: [Int64] = []
    @ObservationIgnored private var listeners: [@MainActor ([GameEvent]) -> Void] = []
    @ObservationIgnored private var namer: @MainActor (String) -> String = { $0 }
    @ObservationIgnored private var timer: Task<Void, Never>?
    @ObservationIgnored private var syncTask: Task<Void, Never>?
    /// Bumped by `reset()`: a request started for the previous session is ignored.
    @ObservationIgnored private var generation = 0

    public static let recentLimit = 30

    public init(service: any StateService) {
        self.service = service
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
        publish(events)
        scheduleResync()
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
    }

    private func publish(_ events: [GameEvent]) {
        guard !events.isEmpty else { return }
        let lines = GameEvent.lines(events, name: namer)
        recent = Array((lines + recent).prefix(Self.recentLimit))
        for l in listeners { l(events) }
    }

    /// One sync when the next visible timer ends (a craft finishing, a buff running out), so
    /// the inventory catches up without polling.
    private func scheduleResync() {
        timer?.cancel()
        guard let snap = snapshot, let deadline = snap.nextDeadline else { return }
        let wait = max(deadline.timeIntervalSince(snap.raw.serverTime), 1) + 0.5
        timer = Task { [weak self] in
            try? await Task.sleep(for: .seconds(wait))
            guard !Task.isCancelled else { return }
            await self?.sync()
        }
    }
}
