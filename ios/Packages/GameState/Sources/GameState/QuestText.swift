import Foundation
import GameContent

/// Display text for quest objectives, from the objective's kind and its content keys.
public enum QuestText {
    @MainActor
    public static func label(_ o: ObjectiveDef, content: ContentStore) -> String {
        let subject = o.subject.map(content.name) ?? ""
        switch o.kind {
        case "craft_items": return String(localized: "Craft \(subject)")
        case "produce_items": return String(localized: "Produce \(subject)")
        case "sell_items": return String(localized: "Sell \(subject)")
        case "use_items": return String(localized: "Use \(subject)")
        case "defeat_monsters": return String(localized: "Defeat \(subject)")
        case "clear_biome":
            let difficulty = o.raw["difficulty"]?.stringValue ?? ""
            return String(localized: "Win fights in \(subject) (\(difficulty))")
        case "reach_level":
            let level = o.raw["level"]?.int64Value ?? 0
            return String(localized: "Reach \(subject) level \(level)")
        case "upgrade_equipment":
            let level = o.raw["level"]?.int64Value ?? 0
            return String(localized: "Upgrade \(subject) to +\(level)")
        case "deliver_items":
            let items = Amounts(o.raw["items"]).entries.map { "\($0.qty) \(content.name($0.key))" }
            return String(localized: "Deliver \(items.formatted(.list(type: .and)))")
        case "pay_gold":
            return String(localized: "Pay \(o.raw["gold"]?.int64Value ?? 0) gold")
        default:
            return subject.isEmpty ? o.kind : subject
        }
    }

    /// One line per reward: gold, items, equipment, XP.
    @MainActor
    public static func rewards(_ q: QuestDef, content: ContentStore) -> [String] {
        var out: [String] = []
        if q.rewardGold > 0 { out.append(String(localized: "\(q.rewardGold) gold")) }
        out += q.rewardItems.entries.map { "\($0.qty) × \(content.name($0.key))" }
        out += q.rewardEquipment.map(content.name)
        out += q.rewardXP.entries.map { String(localized: "\($0.qty) \(content.name($0.key)) XP") }
        return out
    }
}
