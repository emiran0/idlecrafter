import DesignSystem
import Foundation
import GameContent
import GameState

/// What the Skills screens show about crafting. These checks only grey out buttons and
/// explain why; the server decides (a stale state just gets a refusal and a resync).
@MainActor
public enum SkillsLogic {
    public enum Blocker: Equatable, Sendable {
        case level(category: String, needed: Int)
        case stationTier(needed: Int)
        case missingInputs
        case notEnoughGold
    }

    /// Crafting a new instance (tier 1) or taking an owned one to its next tier (D27).
    public struct CraftOption: Identifiable, Equatable, Sendable {
        public let equipment: String
        public let tier: Int
        /// The instance being tiered up; `nil` crafts a new one.
        public let instance: Int64?
        public let cost: CraftCost
        public let levelReq: Int
        public let blockers: [Blocker]
        public var id: String { "\(equipment)#\(tier)#\(instance ?? 0)" }
        public var isAvailable: Bool { blockers.isEmpty }
    }

    public static func costLines(_ inputs: Amounts, times: Int64 = 1, snapshot: PlayerSnapshot) -> [CostView.Line] {
        inputs.entries.map { CostView.Line(key: $0.key, need: $0.qty * times, have: snapshot.qty($0.key)) }
    }

    public static func canAfford(_ inputs: Amounts, times: Int64 = 1, snapshot: PlayerSnapshot) -> Bool {
        inputs.entries.allSatisfy { snapshot.qty($0.key) >= $0.qty * times }
    }

    /// Craft and tier-up options for one equipment entry.
    public static func craftOptions(_ def: EquipmentDef, snapshot: PlayerSnapshot) -> [CraftOption] {
        let level = snapshot.level(def.category)
        var out: [CraftOption] = []
        let owned = snapshot.instances(of: def.key)
        // At the maximum count only tier-ups are left to show.
        if let first = def.tier(1), let cost = first.craft, owned.count < def.maxInstances {
            let b = costBlockers(cost, levelReq: first.levelReq, level: level, category: def.category, snapshot: snapshot)
            out.append(CraftOption(equipment: def.key, tier: 1, instance: nil, cost: cost, levelReq: first.levelReq, blockers: b))
        }
        let now = snapshot.serverNow()
        for inst in owned.sorted(by: { $0.id < $1.id }) where inst.readyAt <= now {
            let nextTier = Int(inst.tier) + 1
            guard let t = def.tier(nextTier), let cost = t.craft else { continue }
            let b = costBlockers(cost, levelReq: t.levelReq, level: level, category: def.category, snapshot: snapshot)
            out.append(CraftOption(equipment: def.key, tier: nextTier, instance: inst.id, cost: cost, levelReq: t.levelReq, blockers: b))
        }
        return out
    }

    private static func costBlockers(_ cost: CraftCost, levelReq: Int, level: Int, category: String, snapshot: PlayerSnapshot) -> [Blocker] {
        var b: [Blocker] = []
        if level < levelReq { b.append(.level(category: category, needed: levelReq)) }
        if !canAfford(cost.inputs, snapshot: snapshot) { b.append(.missingInputs) }
        if snapshot.gold < cost.gold { b.append(.notEnoughGold) }
        return b
    }

    /// Why a recipe can't be queued on this station right now (empty = it can).
    public static func recipeBlockers(_ r: RecipeDef, stationTier: Int, snapshot: PlayerSnapshot) -> [Blocker] {
        var b: [Blocker] = []
        if stationTier < r.minStationTier { b.append(.stationTier(needed: r.minStationTier)) }
        for (cat, need) in r.levelReq.sorted(by: { $0.key < $1.key }) where snapshot.level(cat) < Int(need) {
            b.append(.level(category: cat, needed: Int(need)))
        }
        if !canAfford(r.inputs, snapshot: snapshot) { b.append(.missingInputs) }
        return b
    }

    /// The most units of a recipe the inventory can pay for (inputs are taken when queued).
    public static func maxCount(_ r: RecipeDef, snapshot: PlayerSnapshot, cap: Int64 = 9_999) -> Int64 {
        let limits = r.inputs.entries.filter { $0.qty > 0 }.map { snapshot.qty($0.key) / $0.qty }
        return min(limits.min() ?? cap, cap)
    }

    /// The pieces of one kind still being crafted, soonest done first.
    public static func inProgress(_ def: EquipmentDef, snapshot: PlayerSnapshot) -> [InstanceView] {
        let now = snapshot.serverNow()
        return snapshot.instances(of: def.key).filter { $0.readyAt > now }.sorted { ($0.readyAt, $0.id) < ($1.readyAt, $1.id) }
    }

    /// Equipment of a category being crafted or with something to craft: what is under way or
    /// craftable now first (so a row stays where it was tapped), then by level.
    public static func craftable(category: String, snapshot: PlayerSnapshot, content: ContentStore) -> [EquipmentDef] {
        content.equipment
            .filter { $0.category == category }
            .map { ($0, craftOptions($0, snapshot: snapshot), !inProgress($0, snapshot: snapshot).isEmpty) }
            .filter { !$0.1.isEmpty || $0.2 }
            .sorted { a, b in
                let ka = (a.2 || a.1.contains(where: \.isAvailable) ? 0 : 1, a.0.tiers.map(\.levelReq).min() ?? 0, a.0.name)
                let kb = (b.2 || b.1.contains(where: \.isAvailable) ? 0 : 1, b.0.tiers.map(\.levelReq).min() ?? 0, b.0.name)
                return ka < kb
            }
            .map(\.0)
    }

    /// Finished weapons and armour of this category, by name.
    public static func gear(category: String, snapshot: PlayerSnapshot, content: ContentStore) -> [InstanceView] {
        let now = snapshot.serverNow()
        return snapshot.instances
            .filter { $0.readyAt <= now && content.equipment($0.key)?.isWearable == true && content.categoryOf($0.key) == category }
            .sorted { (content.name($0.key), $0.id) < (content.name($1.key), $1.id) }
    }

    /// Station instances whose recipes belong to this category, or whose equipment does.
    public static func stations(category: String, snapshot: PlayerSnapshot, content: ContentStore) -> [InstanceView] {
        snapshot.instances
            .filter { content.equipment($0.key)?.kind == .station && content.categoryOf($0.key) == category }
            .sorted { ($0.key, $0.id) < ($1.key, $1.id) }
    }
}
