import Core
import Foundation

// Typed, read-only views over the content bundle's JSON (CONTENT §3). They only read what the
// server sends; the server keeps every rule. Unknown or missing fields fall back to neutral
// values, so an older app keeps working with a newer bundle.

/// `{ "<key>": <qty> }` maps (inputs, outputs, rewards), sorted by key for stable display.
public struct Amounts: Sendable, Hashable {
    public let entries: [(key: String, qty: Int64)]

    public init(_ value: JSONValue?) {
        entries = (value?.objectValue ?? [:])
            .compactMap { k, v in v.int64Value.map { (k, $0) } }
            .sorted { $0.0 < $1.0 }
            .map { (key: $0.0, qty: $0.1) }
    }

    public init(_ pairs: [String: Int64]) {
        entries = pairs.sorted { $0.key < $1.key }.map { (key: $0.key, qty: $0.value) }
    }

    public var isEmpty: Bool { entries.isEmpty }
    public subscript(key: String) -> Int64 { entries.first { $0.key == key }?.qty ?? 0 }

    public static func == (a: Amounts, b: Amounts) -> Bool {
        a.entries.map(\.key) == b.entries.map(\.key) && a.entries.map(\.qty) == b.entries.map(\.qty)
    }

    public func hash(into h: inout Hasher) {
        for e in entries {
            h.combine(e.key)
            h.combine(e.qty)
        }
    }
}

/// Fields every displayable entry has.
public protocol ContentDef: Sendable, Identifiable where ID == String {
    var key: String { get }
    var name: String { get }
}

extension ContentDef {
    public var id: String { key }
}

private extension JSONValue {
    var name: String { self["name"]?.stringValue ?? self["key"]?.stringValue ?? "" }
    var text: String { self["description"]?.stringValue ?? "" }
    func int(_ k: String, _ d: Int64 = 0) -> Int64 { self[k]?.int64Value ?? d }
    func double(_ k: String, _ d: Double = 0) -> Double { self[k]?.doubleValue ?? d }
    func string(_ k: String) -> String? { self[k]?.stringValue }
    func levels(_ k: String) -> [String: Int64] {
        (self[k]?.objectValue ?? [:]).compactMapValues(\.int64Value)
    }
}

public struct CategoryDef: ContentDef {
    public let key: String
    public let name: String
    public let icon: String
    /// XP needed to reach level `i + 1` (index 0 is level 1, always 0).
    public let thresholds: [Int64]

    init(_ raw: JSONValue) {
        key = raw.string("key") ?? ""
        name = raw.name
        icon = raw.string("icon") ?? key
        let curve = raw["level_curve"]
        switch curve?.string("kind") {
        case "table":
            thresholds = (curve?["xp"]?.arrayValue ?? []).compactMap(\.int64Value)
        case "geometric":
            // Level 2 needs `first`, ×`ratio` per level after (domain::progression::level_for).
            let first = curve?.double("first") ?? 0
            let ratio = curve?.double("ratio", 1) ?? 1
            let maxLevel = Int(curve?.int("max_level", 1) ?? 1)
            var t: [Int64] = [0]
            var need = first
            for _ in 1..<Swift.max(maxLevel, 1) {
                t.append(Int64(need))
                need *= ratio
            }
            thresholds = t
        default:
            thresholds = [0]
        }
    }

    public var maxLevel: Int { max(thresholds.count, 1) }

    /// Progress within the current level, 0…1 (1 at the maximum level).
    public func progress(level: Int, xp: Int64) -> Double {
        guard level < maxLevel, level >= 1 else { return 1 }
        let lo = thresholds[level - 1], hi = thresholds[level]
        guard hi > lo else { return 1 }
        return min(max(Double(xp - lo) / Double(hi - lo), 0), 1)
    }

    /// XP of the next level, or `nil` at the maximum.
    public func nextThreshold(level: Int) -> Int64? {
        level >= 1 && level < maxLevel ? thresholds[level] : nil
    }
}

public struct ItemDef: ContentDef {
    public let key: String
    public let name: String
    public let description: String
    public let category: String
    public let goldValue: Int64
    public let tags: [String]
    public let untradable: Bool

    init(_ raw: JSONValue) {
        key = raw.string("key") ?? ""
        name = raw.name
        description = raw.text
        category = raw.string("category") ?? ""
        goldValue = raw.int("gold_value")
        tags = (raw["tags"]?.arrayValue ?? []).compactMap(\.stringValue)
        untradable = raw["untradable"]?.boolValue ?? false
    }
}

public struct CraftCost: Sendable, Hashable {
    public let inputs: Amounts
    public let gold: Int64
    public let seconds: Int64
}

public struct EquipmentTierDef: Sendable, Hashable {
    public let tier: Int
    public let levelReq: Int
    public let craft: CraftCost?
    public let stats: [String: Double]
    public let queueSlots: Int
}

public struct EquipmentDef: ContentDef {
    public enum Kind: String, Sendable { case tool, station, weapon, armour, other }

    public let key: String
    public let name: String
    public let description: String
    public let kind: Kind
    public let category: String
    public let slot: String?
    public let maxInstances: Int
    public let untradable: Bool
    public let tiers: [EquipmentTierDef]
    public let upgradeTable: String?

    init(_ raw: JSONValue) {
        key = raw.string("key") ?? ""
        name = raw.name
        description = raw.text
        kind = Kind(rawValue: raw.string("kind") ?? "") ?? .other
        category = raw.string("category") ?? ""
        slot = raw.string("slot")
        maxInstances = Int(raw.int("max_instances", 1))
        untradable = raw["untradable"]?.boolValue ?? false
        upgradeTable = raw.string("upgrade_table")
        tiers = (raw["tiers"]?.arrayValue ?? []).map { t in
            EquipmentTierDef(
                tier: Int(t.int("tier", 1)),
                levelReq: Int(t.int("level_req", 1)),
                craft: t["craft"].map {
                    CraftCost(inputs: Amounts($0["inputs"]), gold: $0.int("gold"), seconds: $0.int("seconds"))
                },
                stats: (t["stats"]?.objectValue ?? [:]).compactMapValues(\.doubleValue),
                queueSlots: Int(t.int("queue_slots"))
            )
        }
    }

    public func tier(_ n: Int) -> EquipmentTierDef? { tiers.first { $0.tier == n } }
    public var isWearable: Bool { slot != nil }
}

public struct ProducerOutput: Sendable, Hashable {
    public let item: String
    public let chance: Double
    public let qty: Int64
    public let inputs: Amounts
}

public struct ProducerDef: Sendable, Hashable, Identifiable {
    public let equipment: String
    public let tier: Int
    public let tickSeconds: Int64
    public let storageCap: Int64?
    public let outputs: [ProducerOutput]
    public var id: String { "\(equipment)@\(tier)" }

    init(_ raw: JSONValue) {
        equipment = raw.string("equipment") ?? ""
        tier = Int(raw.int("tier", 1))
        tickSeconds = raw.int("tick_seconds", 1)
        storageCap = raw["storage_cap"]?.int64Value
        outputs = (raw["outputs"]?.arrayValue ?? []).map {
            ProducerOutput(
                item: $0.string("item") ?? "", chance: $0.double("chance"), qty: $0.int("qty", 1),
                inputs: Amounts($0["inputs"]))
        }
    }
}

public struct RecipeDef: ContentDef {
    public let key: String
    public let name: String
    public let station: String
    public let minStationTier: Int
    public let levelReq: [String: Int64]
    public let inputs: Amounts
    public let outputs: Amounts
    public let seconds: Int64

    init(_ raw: JSONValue, name: String) {
        key = raw.string("key") ?? ""
        self.name = name
        station = raw.string("station") ?? ""
        minStationTier = Int(raw.int("min_station_tier", 1))
        levelReq = raw.levels("level_req")
        inputs = Amounts(raw["inputs"])
        outputs = Amounts(raw["outputs"])
        seconds = raw.int("seconds")
    }
}

public struct EffectDef: Sendable, Hashable {
    public let kind: String
    public let raw: JSONValue
    public var amount: Int64 { raw["amount"]?.int64Value ?? 0 }
    public var stat: String? { raw["stat"]?.stringValue }
    public var op: String? { raw["op"]?.stringValue }
    public var value: Double { raw["value"]?.doubleValue ?? 0 }
    public var durationSeconds: Int64? { raw["duration_seconds"]?.int64Value }
}

public struct ConsumableDef: Sendable, Hashable, Identifiable {
    public let item: String
    public let effects: [EffectDef]
    public var id: String { item }
    /// Energy restored by one, 0 when it doesn't restore any.
    public var energy: Int64 { effects.filter { $0.kind == "restore_energy" }.map(\.amount).reduce(0, +) }

    init(_ raw: JSONValue) {
        item = raw.string("item") ?? ""
        effects = (raw["effects"]?.arrayValue ?? []).map {
            EffectDef(kind: $0.string("kind") ?? "", raw: $0)
        }
    }
}

public struct UnlockDef: Sendable, Hashable {
    public let levels: [String: Int64]
    public let quest: String?

    init(_ raw: JSONValue?) {
        levels = raw?.levels("level") ?? [:]
        quest = raw?.string("quest")
    }
}

public struct DifficultyDef: Sendable, Hashable, Identifiable {
    public let key: String
    public let unlock: UnlockDef
    public var id: String { key }
}

public struct BiomeDef: ContentDef {
    public let key: String
    public let name: String
    public let description: String
    public let unlock: UnlockDef
    public let difficulties: [DifficultyDef]

    init(_ raw: JSONValue) {
        key = raw.string("key") ?? ""
        name = raw.name
        description = raw.text
        unlock = UnlockDef(raw["unlock"])
        difficulties = (raw["difficulties"]?.arrayValue ?? []).map {
            DifficultyDef(key: $0.string("key") ?? "", unlock: UnlockDef($0["unlock"]))
        }
    }
}

public struct MonsterDef: ContentDef {
    public let key: String
    public let name: String
    public let description: String
    public let level: Int
    public let stats: [String: Double]
    public let xp: Int64
    public let loot: String?

    init(_ raw: JSONValue) {
        key = raw.string("key") ?? ""
        name = raw.name
        description = raw.text
        level = Int(raw.int("level", 1))
        stats = (raw["stats"]?.objectValue ?? [:]).compactMapValues(\.doubleValue)
        xp = raw.int("xp")
        loot = raw.string("loot")
    }
}

public struct LootDrop: Sendable, Hashable {
    public let item: String
    public let chance: Double
}

public struct LootTableDef: Sendable, Hashable, Identifiable {
    public let key: String
    public let drops: [LootDrop]
    public var id: String { key }

    init(_ raw: JSONValue) {
        key = raw.string("key") ?? ""
        drops = (raw["drops"]?.arrayValue ?? []).map {
            LootDrop(item: $0.string("item") ?? "", chance: $0.double("chance"))
        }
    }
}

public struct QuestGroupDef: ContentDef {
    public let key: String
    public let name: String
    public let description: String
    public let order: Int64
}

public struct ObjectiveDef: Sendable, Hashable {
    /// `craft_items`, `produce_items`, `sell_items`, `use_items`, `clear_biome`, …
    public let kind: String
    public let raw: JSONValue
    /// The thing it's about (item, monster, equipment, biome or category), when there is one.
    public var subject: String? {
        raw["item"]?.stringValue ?? raw["monster"]?.stringValue ?? raw["equipment"]?.stringValue
            ?? raw["biome"]?.stringValue ?? raw["category"]?.stringValue
    }
}

public struct QuestDef: ContentDef {
    public let key: String
    public let name: String
    public let text: String
    public let group: String
    public let objectives: [ObjectiveDef]
    public let rewardGold: Int64
    public let rewardItems: Amounts
    public let rewardEquipment: [String]
    public let rewardXP: Amounts

    init(_ raw: JSONValue) {
        key = raw.string("key") ?? ""
        name = raw.string("title") ?? raw.name
        text = raw.string("text") ?? ""
        group = raw.string("group") ?? ""
        objectives = (raw["objectives"]?.arrayValue ?? []).map {
            ObjectiveDef(kind: $0.string("kind") ?? "", raw: $0)
        }
        let r = raw["rewards"]
        rewardGold = r?.int("gold") ?? 0
        rewardItems = Amounts(r?["items"])
        rewardEquipment = (r?["equipment"]?.arrayValue ?? []).compactMap(\.stringValue)
        rewardXP = Amounts(r?["xp"])
    }
}

public struct AchievementDef: ContentDef {
    public let key: String
    public let name: String
    public let description: String
    public let category: String

    init(_ raw: JSONValue) {
        key = raw.string("key") ?? ""
        name = raw.name
        description = raw.text
        category = raw.string("category") ?? ""
    }
}

// MARK: - Catalog

/// Every typed list, built once per bundle (lists are read on every view update).
public struct Catalog: Sendable {
    public var categories: [CategoryDef] = []
    public var items: [ItemDef] = []
    public var equipment: [EquipmentDef] = []
    public var producers: [ProducerDef] = []
    public var recipes: [RecipeDef] = []
    public var consumables: [ConsumableDef] = []
    public var biomes: [BiomeDef] = []
    public var monsters: [MonsterDef] = []
    public var lootTables: [LootTableDef] = []
    public var questGroups: [QuestGroupDef] = []
    public var quests: [QuestDef] = []
    public var achievements: [AchievementDef] = []

    public init() {}

    init(_ b: ContentBundle, name: (String) -> String) {
        func live(_ kind: String) -> [JSONValue] {
            (b.entries[kind] ?? []).filter { $0["deprecated"]?.boolValue != true }
        }
        categories = live("category").map(CategoryDef.init)
        items = live("item").map(ItemDef.init)
        equipment = live("equipment").map(EquipmentDef.init)
        producers = live("producer").map(ProducerDef.init)
        recipes = live("recipe").map { RecipeDef($0, name: name(Amounts($0["outputs"]).entries.first?.key ?? "")) }
        consumables = live("consumable").map(ConsumableDef.init)
        biomes = live("biome").map(BiomeDef.init)
        monsters = live("monster").map(MonsterDef.init)
        lootTables = live("loot_table").map(LootTableDef.init)
        questGroups = live("quest_group").map {
            QuestGroupDef(
                key: $0["key"]?.stringValue ?? "", name: $0["name"]?.stringValue ?? "",
                description: $0["description"]?.stringValue ?? "", order: $0["order"]?.int64Value ?? 0)
        }
        .sorted { ($0.order, $0.key) < ($1.order, $1.key) }
        quests = live("quest").map(QuestDef.init)
        achievements = live("achievement").map(AchievementDef.init)
    }
}

// MARK: - Lookups

extension ContentStore {
    /// Every raw entry of a kind, keyed or not (producers and consumables have no `key`).
    public func rawEntries(kind: String) -> [JSONValue] {
        bundle?.entries[kind] ?? []
    }

    public var categories: [CategoryDef] { catalog.categories }
    public func category(_ key: String) -> CategoryDef? { catalog.categories.first { $0.key == key } }

    public var items: [ItemDef] { catalog.items }
    public func item(_ key: String) -> ItemDef? { catalog.items.first { $0.key == key } }

    public var equipment: [EquipmentDef] { catalog.equipment }
    public func equipment(_ key: String) -> EquipmentDef? { catalog.equipment.first { $0.key == key } }

    public var producers: [ProducerDef] { catalog.producers }
    public func producer(equipment: String, tier: Int) -> ProducerDef? {
        catalog.producers.first { $0.equipment == equipment && $0.tier == tier }
    }

    public var recipes: [RecipeDef] { catalog.recipes }
    public func recipe(_ key: String) -> RecipeDef? { catalog.recipes.first { $0.key == key } }

    public var consumables: [ConsumableDef] { catalog.consumables }
    public func consumable(_ item: String) -> ConsumableDef? { catalog.consumables.first { $0.item == item } }

    public var biomes: [BiomeDef] { catalog.biomes }
    public func biome(_ key: String) -> BiomeDef? { catalog.biomes.first { $0.key == key } }

    public var monsters: [MonsterDef] { catalog.monsters }
    public func monster(_ key: String) -> MonsterDef? { catalog.monsters.first { $0.key == key } }

    public var lootTables: [LootTableDef] { catalog.lootTables }

    public var questGroups: [QuestGroupDef] { catalog.questGroups }
    public var quests: [QuestDef] { catalog.quests }
    public func quest(_ key: String) -> QuestDef? { catalog.quests.first { $0.key == key } }

    public var achievements: [AchievementDef] { catalog.achievements }
    public func achievement(_ key: String) -> AchievementDef? { catalog.achievements.first { $0.key == key } }
    /// `config.equipment_slots`, in content order.
    public var equipmentSlots: [String] {
        (bundle?.config["equipment_slots"]?.arrayValue ?? []).compactMap(\.stringValue)
    }

    /// `config.stats` (player and monster stats), in content order.
    public var statNames: [String] {
        (bundle?.config["stats"]?.arrayValue ?? []).compactMap(\.stringValue)
    }

    /// `config.combat.category`: the category whose level is the combat level (D26).
    public var combatCategory: String? { bundle?.config["combat"]?["category"]?.stringValue }

    /// `config.market.quick_sell_mult`.
    public var quickSellMultiplier: Double { bundle?.config["market"]?["quick_sell_mult"]?.doubleValue ?? 1 }

    /// `config.market.fee_pct`.
    public var marketFeePct: Int64 { bundle?.config["market"]?["fee_pct"]?.int64Value ?? 0 }

    /// `config.market.listing_hours`.
    public var listingHours: Int64 { bundle?.config["market"]?["listing_hours"]?.int64Value ?? 0 }

    /// `config.market.max_unit_price`.
    public var maxUnitPrice: Int64 { bundle?.config["market"]?["max_unit_price"]?.int64Value ?? Int64.max }

    /// `config.chat.max_len`.
    public var chatMaxLength: Int { Int(bundle?.config["chat"]?["max_len"]?.int64Value ?? 300) }

    /// The icon of an entry: its `icon` field, or the key itself.
    public func iconKey(_ key: String) -> String { entry(key)?.raw["icon"]?.stringValue ?? key }

    /// Resolves an entry key or an icon key to its icon URL.
    public func resolvedIconURL(_ key: String) -> URL? { iconURL(key) ?? iconURL(iconKey(key)) }

    /// Category of an item or equipment, or `""`.
    public func categoryOf(_ key: String) -> String { entry(key)?.category ?? "" }
}
