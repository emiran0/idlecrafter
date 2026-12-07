import APIClient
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

    /// Earliest server time something visible finishes: an instance being crafted, a job, an
    /// effect running out, the head job of a station. Producer ticks are left out (they're shown with a local countdown).
    public var nextDeadline: Date? {
        var dates: [Date] = raw.instances.map(\.readyAt)
        for i in raw.instances {
            // The whole head job, not each unit: units can take seconds, and the UI projects
            // finished units locally in the meantime.
            if let head = i.queue.first, head.count > head.done {
                dates.append(head.endsAt)
            }
        }
        dates += raw.effects.map(\.expiresAt)
        return dates.filter { $0 > raw.serverTime }.min()
    }
}

extension JobView {
    /// Server time the unit in progress ends (head job only).
    public var unitEndsAt: Date { unitStartedAt.addingTimeInterval(TimeInterval(unitSeconds)) }
    /// Server time the whole job ends (head job only).
    public var endsAt: Date { unitStartedAt.addingTimeInterval(TimeInterval(unitSeconds * max(count - done, 0))) }
}
