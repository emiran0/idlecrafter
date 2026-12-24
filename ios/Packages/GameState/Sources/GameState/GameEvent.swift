import APIClient
import Core
import Foundation
import OpenAPIRuntime

/// One domain event (`{ "type": "item_crafted", … }`, BACKEND §3), or a realtime note
/// (`friend_event`, `market_event`).
public struct GameEvent: Sendable, Equatable, Identifiable {
    public let id = UUID()
    public let type: String
    public let fields: JSONValue
    public let at: Date

    public init(type: String, fields: JSONValue, at: Date = Date()) {
        self.type = type
        self.fields = fields
        self.at = at
    }

    public init?(_ value: JSONValue, at: Date = Date()) {
        if let t = value["type"]?.stringValue {
            self.init(type: t, fields: value, at: at)
        } else if let kind = value["friend_event"]?.stringValue {
            self.init(type: "friend_\(kind)", fields: value, at: at)
        } else if let kind = value["market_event"]?.stringValue {
            self.init(type: "market_\(kind)", fields: value, at: at)
        } else {
            return nil
        }
    }

    public static func == (a: GameEvent, b: GameEvent) -> Bool { a.id == b.id }

    public func string(_ key: String) -> String? { fields[key]?.stringValue }
    public func int(_ key: String) -> Int64 { fields[key]?.int64Value ?? 0 }

    public static func decode(_ events: [OpenAPIObjectContainer], at: Date = Date()) -> [GameEvent] {
        events.compactMap { GameEvent(JSONValue($0), at: at) }
    }

    public var isFriendNote: Bool { type.hasPrefix("friend_") }
    public var isMarketNote: Bool { type.hasPrefix("market_") || type == "instance_received" }
}

/// What a batch of events means to the player, one line each, for Home and toasts.
public struct EventLine: Sendable, Identifiable, Equatable {
    public enum Tone: Sendable { case neutral, good, great }
    public let id = UUID()
    public let text: String
    public let icon: String?
    public let tone: Tone
    public let at: Date

    public static func == (a: EventLine, b: EventLine) -> Bool { a.id == b.id }
}

extension GameEvent {
    /// Summarises a batch: production is totalled per item; noisy bookkeeping events
    /// (items consumed, stats, XP ticks, rank) are left out.
    @MainActor
    public static func lines(_ events: [GameEvent], name: (String) -> String) -> [EventLine] {
        var produced: [String: Int64] = [:]
        var out: [EventLine] = []
        let at = events.first?.at ?? Date()
        for e in events {
            let item = e.string("item") ?? ""
            switch e.type {
            case "item_produced":
                produced[item, default: 0] += e.int("qty")
            case "item_crafted":
                out.append(.init(text: String(localized: "Crafted \(e.int("qty")) \(name(item))"), icon: item, tone: .neutral, at: at))
            // The event comes when the craft starts; it is usable later.
            case "equipment_crafted":
                let key = e.string("equipment") ?? ""
                out.append(.init(text: String(localized: "Started crafting \(name(key))"), icon: key, tone: .neutral, at: at))
            case "equipment_granted":
                let key = e.string("equipment") ?? ""
                out.append(.init(text: String(localized: "New \(name(key))"), icon: key, tone: .good, at: at))
            case "equipment_tier_up":
                let key = e.string("equipment") ?? ""
                out.append(.init(text: String(localized: "Upgrading \(name(key)) to tier \(e.int("tier"))"), icon: key, tone: .good, at: at))
            case "equipment_upgraded":
                let key = e.string("equipment") ?? ""
                out.append(.init(text: String(localized: "\(name(key)) upgraded to +\(e.int("level"))"), icon: key, tone: .good, at: at))
            case "item_sold":
                out.append(.init(text: String(localized: "Sold \(e.int("qty")) \(name(item)) for \(e.int("gold")) gold"), icon: item, tone: .neutral, at: at))
            case "level_up":
                let c = e.string("category") ?? ""
                out.append(.init(text: String(localized: "\(name(c)) reached level \(e.int("level"))!"), icon: c, tone: .great, at: at))
            case "quest_ready":
                let q = e.string("quest") ?? ""
                out.append(.init(text: String(localized: "Quest complete: \(name(q)). Claim your reward!"), icon: nil, tone: .great, at: at))
            case "quest_unlocked":
                let q = e.string("quest") ?? ""
                out.append(.init(text: String(localized: "New quest: \(name(q))"), icon: nil, tone: .good, at: at))
            case "achievement_unlocked":
                let a = e.string("achievement") ?? ""
                out.append(.init(text: String(localized: "Achievement: \(name(a)) (tier \(e.int("tier")))"), icon: a, tone: .great, at: at))
            case "battle_won":
                let m = e.string("monster") ?? ""
                out.append(.init(text: String(localized: "Defeated \(name(m))"), icon: m, tone: .good, at: at))
            case "battle_lost":
                let m = e.string("monster") ?? ""
                out.append(.init(text: String(localized: "Lost to \(name(m))"), icon: m, tone: .neutral, at: at))
            case "market_sold":
                out.append(.init(text: String(localized: "A market listing sold"), icon: nil, tone: .good, at: at))
            case "friend_request_received":
                out.append(.init(text: String(localized: "New friend request"), icon: nil, tone: .neutral, at: at))
            case "friend_accepted":
                out.append(.init(text: String(localized: "A friend request was accepted"), icon: nil, tone: .good, at: at))
            default:
                break
            }
        }
        let made = produced.sorted { $0.key < $1.key }.map { item, qty in
            EventLine(text: String(localized: "Produced \(qty) \(name(item))"), icon: item, tone: .neutral, at: at)
        }
        return made + out
    }
}
