import APIClient
import DesignSystem
import Foundation

public typealias StateView = Components.Schemas.StateView
public typealias GameResponse = Components.Schemas.GameResponse
public typealias InstanceView = Components.Schemas.InstanceView
public typealias JobView = Components.Schemas.JobView
public typealias OpenQuestView = Components.Schemas.OpenQuestView
public typealias EffectView = Components.Schemas.EffectView

/// A read-friendly view of the server's `StateView` (IOS §5). It only reshapes what the server
/// sent; it never computes game outcomes.
public struct PlayerSnapshot: Sendable, Equatable {
    public let raw: StateView
    /// Server clock minus this device's clock when the state arrived. Timers add it to `Date()`
    /// so progress lines up with server timestamps.
    public let clockSkew: TimeInterval

    public init(_ raw: StateView, receivedAt: Date = Date()) {
        self.raw = raw
        clockSkew = raw.serverTime.timeIntervalSince(receivedAt)
    }

    public var gold: Int64 { raw.gold }
    public var energy: Int { Int(raw.energy) }
    public var energyMax: Int { Int(raw.energyMax) }
    public var inventory: [String: Int64] { raw.inventory.additionalProperties }
    public func qty(_ item: String) -> Int64 { raw.inventory.additionalProperties[item] ?? 0 }

    public func level(_ category: String) -> Int { Int(raw.categories.additionalProperties[category]?.level ?? 1) }
    public func xp(_ category: String) -> Int64 { raw.categories.additionalProperties[category]?.xp ?? 0 }
    /// XP where the current level starts (server-computed, D50).
    public func levelXP(_ category: String) -> Int64 { raw.categories.additionalProperties[category]?.levelXp ?? 0 }
    /// XP of the next level, `nil` at the maximum (server-computed, D50).
    public func nextLevelXP(_ category: String) -> Int64? { raw.categories.additionalProperties[category]?.nextLevelXp }
    /// Progress within the current level, 0…1 (1 at the maximum level).
    public func levelProgress(_ category: String) -> Double {
        guard let next = nextLevelXP(category) else { return 1 }
        let start = levelXP(category)
        guard next > start else { return 1 }
        return min(max(Double(xp(category) - start) / Double(next - start), 0), 1)
    }

    public var instances: [InstanceView] { raw.instances }
    public func instance(_ id: Int64) -> InstanceView? { raw.instances.first { $0.id == id } }
    public func instances(of key: String) -> [InstanceView] { raw.instances.filter { $0.key == key } }

    /// Slot → instance id.
    public var equipped: [String: Int64] { raw.equipped.additionalProperties }
    public func slot(of id: Int64) -> String? { equipped.first { $0.value == id }?.key }

    public var openQuests: [OpenQuestView] { raw.quests.open }
    public var claimedQuests: Set<String> { Set(raw.quests.claimed) }
    public var achievementTiers: [String: Int] { raw.achievements.additionalProperties.mapValues(Int.init) }
    public var stats: [String: Int64] { raw.stats.additionalProperties }
    public var combatStats: [String: Double] { raw.combatStats.additionalProperties }
    public var effects: [EffectView] { raw.effects }
    public var totalLevel: Int64 { raw.rank.totalLevel }
    public var totalXP: Int64 { raw.rank.totalXp }

    /// "Now" on the server's clock.
    public func serverNow(_ local: Date = Date()) -> Date { local.addingTimeInterval(clockSkew) }

    /// Not equipped, not enabled, nothing queued and ready: can be listed on the market.
    public func isIdle(_ i: InstanceView, now: Date) -> Bool {
        !i.enabled && i.queue.isEmpty && slot(of: i.id) == nil && i.readyAt <= now
    }

    /// Earliest server time something must be fetched (IOS §5, D49): an instance being
    /// crafted, a station's whole head job, an effect running out. Always honoured.
    public var nextDeadline: Date? {
        var dates: [Date] = raw.instances.map(\.readyAt)
        for i in raw.instances {
            if let head = i.queue.first, head.count > head.done {
                dates.append(head.endsAt)
            }
        }
        dates += raw.effects.map(\.expiresAt)
        return dates.filter { $0 > raw.serverTime }.min()
    }

    /// Earliest server time production can have moved on (D49): an enabled producer's next
    /// roll, or the end of the unit a station is working on. Only honoured while a screen that
    /// shows production is on screen, and at most every `GameStore.productionFloor` (D60). Producers
    /// `full` says can't produce (storage cap reached) are left out.
    public func nextProductionChange(skipping full: (InstanceView) -> Bool = { _ in false }) -> Date? {
        var dates: [Date] = raw.instances.compactMap { $0.enabled && !full($0) ? $0.nextTickAt : nil }
        for i in raw.instances {
            if let head = i.queue.first, head.count > head.done {
                dates.append(head.unitEndsAt)
            }
        }
        return dates.filter { $0 > raw.serverTime }.min()
    }
}

extension InstanceView {
    /// When this producer rolls next, as seen at server time `now`: rolls keep their rhythm
    /// between syncs. Display only (D60): what a roll makes is known at the next sync. `nil`
    /// when it isn't running, or its last known roll has passed and the server didn't say how
    /// long one takes.
    public func nextRoll(at now: Date) -> Date? {
        guard enabled, let next = nextTickAt else { return nil }
        if next > now { return next }
        guard let seconds = tickSeconds, seconds > 0 else { return nil }
        let length = TimeInterval(seconds)
        let passed = (now.timeIntervalSince(next) / length).rounded(.down) + 1
        return next.addingTimeInterval(passed * length)
    }

    /// Server time a station's last queued job ends; `nil` with an empty queue. Unit times are
    /// fixed when a job is queued and each job starts the moment the one before it ends.
    public var queueEndsAt: Date? {
        guard let head = queue.first else { return nil }
        return queue.dropFirst().reduce(head.endsAt) { $0.addingTimeInterval($1.timeLeft) }
    }
}

extension JobView {
    /// Server time the unit in progress ends (head job only).
    public var unitEndsAt: Date { unitStartedAt.addingTimeInterval(TimeInterval(unitSeconds)) }
    /// Server time the whole job ends (head job only).
    public var endsAt: Date { unitStartedAt.addingTimeInterval(timeLeft) }
    /// Seconds its unfinished units take, from the start of the unit in progress.
    public var timeLeft: TimeInterval { TimeInterval(unitSeconds * max(count - done, 0)) }

    /// The head job as it stands at server time `now`: units the server will have finished by
    /// then are counted, and the bar runs over the current unit. Display only (D49): the next
    /// sync brings the authoritative counts (inputs could run short).
    public func projected(at now: Date) -> (done: Int64, unitStart: Date, unitEnd: Date) {
        let left = max(count - done, 0)
        guard unitSeconds > 0, left > 0 else { return (done, unitStartedAt, unitEndsAt) }
        let elapsed = max(now.timeIntervalSince(unitStartedAt), 0)
        let finished = min(Int64(elapsed / Double(unitSeconds)), left)
        if finished >= left { return (count, endsAt, endsAt) }
        let start = unitStartedAt.addingTimeInterval(TimeInterval(finished * unitSeconds))
        return (done + finished, start, start.addingTimeInterval(TimeInterval(unitSeconds)))
    }
}

extension TurnoverSchedule {
    /// Redraws a station's head job when a unit finishes. `skew` is server minus device time.
    public init(_ job: JobView, skew: TimeInterval) {
        self.init(
            next: job.unitEndsAt.addingTimeInterval(-skew), every: TimeInterval(job.unitSeconds),
            until: job.endsAt.addingTimeInterval(-skew))
    }
}
