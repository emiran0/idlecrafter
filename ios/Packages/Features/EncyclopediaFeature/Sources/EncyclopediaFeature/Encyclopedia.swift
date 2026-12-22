import DesignSystem
import GameContent
import SwiftUI

/// Cross-references in the content bundle (LEGACY: "Info/encyclopaedia"). Content only, no
/// player data.
@MainActor
public enum EncyclopediaLogic {
    public struct Source: Identifiable, Equatable {
        public enum Kind: Equatable { case producer(tier: Int, chance: Double), recipe(station: String), loot(chance: Double), craft }
        public let key: String
        public let kind: Kind
        public var id: String {
            switch kind {
            case .producer(let t, _): "p.\(key).\(t)"
            case .recipe(let s): "r.\(key).\(s)"
            case .loot: "l.\(key)"
            case .craft: "c.\(key)"
            }
        }
    }

    /// Where an item comes from: producers, recipes, monster drops.
    public static func sources(of item: String, content: ContentStore) -> [Source] {
        var out: [Source] = []
        for p in content.producers {
            for o in p.outputs where o.item == item {
                out.append(Source(key: p.equipment, kind: .producer(tier: p.tier, chance: o.chance)))
            }
        }
        for r in content.recipes where r.outputs[item] > 0 {
            out.append(Source(key: r.key, kind: .recipe(station: r.station)))
        }
        for m in content.monsters {
            guard let loot = content.lootTables.first(where: { $0.key == m.loot }) else { continue }
            for d in loot.drops where d.item == item {
                out.append(Source(key: m.key, kind: .loot(chance: d.chance)))
            }
        }
        return out
    }

    /// What uses an item: recipes, equipment crafting, producer inputs.
    public static func uses(of item: String, content: ContentStore) -> [String] {
        var keys: [String] = []
        keys += content.recipes.filter { $0.inputs[item] > 0 }.map(\.key)
        keys += content.equipment.filter { $0.tiers.contains { $0.craft?.inputs[item] ?? 0 > 0 } }.map(\.key)
        keys += content.producers.filter { $0.outputs.contains { $0.inputs[item] > 0 } }.map(\.equipment)
        var seen = Set<String>()
        return keys.filter { seen.insert($0).inserted }
    }

    /// Biomes a monster appears in.
    public static func biomes(of monster: String, content: ContentStore) -> [String] {
        content.rawEntries(kind: "biome").compactMap { b in
            let monsters = (b["monsters"]?.arrayValue ?? []).compactMap { $0["monster"]?.stringValue }
            return monsters.contains(monster) ? b["key"]?.stringValue : nil
        }
    }

    public static func monsters(in biome: String, content: ContentStore) -> [String] {
        let raw = content.rawEntries(kind: "biome").first { $0["key"]?.stringValue == biome }
        return (raw?["monsters"]?.arrayValue ?? []).compactMap { $0["monster"]?.stringValue }
    }
}

/// The browser. Push it inside a `NavigationStack`.
public struct EncyclopediaView: View {
    @Environment(ContentStore.self) private var content
    @State private var kind = 0
    @State private var search = ""

    public init() {}

    public var body: some View {
        GameScreen(Text("Encyclopaedia"), back: true, spacing: 10) {
            NotchedPicker(
                selection: $kind,
                [.init(0, "Items"), .init(1, "Equipment"), .init(2, "Monsters"), .init(3, "Biomes")])
            SearchField("Search", text: $search)
            ForEach(rows, id: \.key) { row in
                NavigationLink(value: EntryRoute(key: row.key)) {
                    HStack(spacing: 12) {
                        PixelIcon(key: content.iconKey(row.key), size: 36).padding(4).plate(.well).accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: row.name).font(Typography.display(16, relativeTo: .headline))
                            if !row.detail.isEmpty {
                                Text(verbatim: row.detail).font(.game(.caption)).foregroundStyle(Palette.textSecondary)
                            }
                        }
                        Spacer(minLength: 0)
                        GlyphIcon(.right, size: 14)
                    }
                    .panel(padding: 8)
                }
                .buttonStyle(.card)
                .accessibilityIdentifier("encyclopedia.row.\(row.key)")
            }
        }
        .navigationDestination(for: EntryRoute.self) { EntryScreen(key: $0.key) }
    }

    private var rows: [(key: String, name: String, detail: String)] {
        let all: [(String, String, String)] = switch kind {
        case 0: content.items.map { ($0.key, $0.name, content.name($0.category)) }
        case 1: content.equipment.map { ($0.key, $0.name, content.name($0.category)) }
        case 2: content.monsters.map { ($0.key, $0.name, String(localized: "Level \($0.level)")) }
        default: content.biomes.map { ($0.key, $0.name, "") }
        }
        return all
            .filter { search.isEmpty || $0.1.localizedCaseInsensitiveContains(search) }
            .sorted { $0.1 < $1.1 }
            .map { (key: $0.0, name: $0.1, detail: $0.2) }
    }
}

/// One entry's page with its own stack, for "More info" links from other screens.
public struct EncyclopediaEntryView: View {
    let key: String

    public init(key: String) {
        self.key = key
    }

    public var body: some View {
        NavigationStack {
            EntryScreen(key: key, isRoot: true)
                .navigationDestination(for: EntryRoute.self) { EntryScreen(key: $0.key) }
        }
    }
}

struct EntryRoute: Hashable, Identifiable {
    let key: String
    var id: String { key }
}

/// One entry's page.
struct EntryScreen: View {
    let key: String
    /// The first page of a sheet closes it; pushed pages go back.
    var isRoot = false
    @Environment(\.dismiss) private var dismiss
    @Environment(ContentStore.self) private var content

    var body: some View {
        GameScreen(Text(verbatim: content.name(key)), back: !isRoot) {
            if isRoot { Button("Close") { dismiss() }.buttonStyle(.game()) }
        } content: {
            HStack(alignment: .top, spacing: 16) {
                PixelIcon(key: content.iconKey(key), size: 96).padding(6).plate(.well)
                    .accessibilityElement()
                    .accessibilityLabel(Text(verbatim: content.name(key)))
                    .accessibilityIdentifier("encyclopedia.entry.\(key)")
                if let d = content.entry(key)?.raw["description"]?.stringValue, !d.isEmpty {
                    Text(verbatim: d).font(.game(.callout))
                }
            }
            .panel()
            if let item = content.item(key) { itemSections(item) }
            if let eq = content.equipment(key) { equipmentSections(eq) }
            if let m = content.monster(key) { monsterSections(m) }
            if content.biome(key) != nil { biomeSections() }
        }
    }

    private func link(_ k: String, _ detail: String = "") -> some View {
        NavigationLink(value: EntryRoute(key: k)) {
            HStack(spacing: 10) {
                PixelIcon(key: content.iconKey(k), size: 28).accessibilityHidden(true)
                Text(verbatim: content.name(k))
                Spacer(minLength: 0)
                if !detail.isEmpty { Text(verbatim: detail).font(.game(.caption)).foregroundStyle(Palette.textSecondary) }
                GlyphIcon(.right, size: 12)
            }
            .frame(minHeight: 36)
        }
        .buttonStyle(.card)
        .accessibilityIdentifier("encyclopedia.link.\(k)")
    }

    @ViewBuilder
    private func itemSections(_ item: ItemDef) -> some View {
        GameSection {
            StatRow(label: String(localized: "Category"), value: content.name(item.category))
            StatRow(label: String(localized: "Value"), value: String(localized: "\(item.goldValue) gold"))
            if let c = content.consumable(item.key), c.energy > 0 {
                StatRow(label: String(localized: "Restores"), value: String(localized: "\(c.energy) energy"))
            }
            if item.untradable { Text("Quest material: can't be traded or sold").font(.game(.caption)) }
        }
        let sources = EncyclopediaLogic.sources(of: item.key, content: content)
        if !sources.isEmpty {
            GameSection("Comes from") {
                ForEach(sources) { s in
                    switch s.kind {
                    case .producer(let tier, let chance):
                        link(s.key, String(localized: "Tier \(tier) · \(Format.percent(chance))"))
                    case .recipe(let station):
                        link(station, String(localized: "Recipe"))
                    case .loot(let chance):
                        link(s.key, String(localized: "Drop · \(Format.percent(chance))"))
                    case .craft:
                        link(s.key)
                    }
                }
            }
        }
        let uses = EncyclopediaLogic.uses(of: item.key, content: content)
        if !uses.isEmpty {
            GameSection("Used for") {
                ForEach(uses, id: \.self) { k in
                    if content.recipe(k) != nil, let out = content.recipe(k)?.outputs.entries.first?.key, out != k {
                        link(out)
                    } else {
                        link(k)
                    }
                }
            }
        }
    }

    @ViewBuilder
    private func equipmentSections(_ eq: EquipmentDef) -> some View {
        GameSection {
            StatRow(label: String(localized: "Category"), value: content.name(eq.category))
            if let slot = eq.slot { StatRow(label: String(localized: "Slot"), value: slot.capitalized) }
            StatRow(label: String(localized: "Max owned"), value: "\(eq.maxInstances)")
        }
        ForEach(eq.tiers, id: \.tier) { t in
            GameSection("Tier \(t.tier)") {
                StatRow(label: String(localized: "Needs level"), value: "\(t.levelReq)")
                ForEach(t.stats.sorted { $0.key < $1.key }, id: \.key) { s in
                    StatRow(label: s.key.capitalized, value: Format.stat(s.value))
                }
                if t.queueSlots > 0 { StatRow(label: String(localized: "Queue slots"), value: "\(t.queueSlots)") }
                if let p = content.producer(equipment: eq.key, tier: t.tier) {
                    ForEach(p.outputs, id: \.item) { o in link(o.item, Format.percent(o.chance)) }
                }
                if let c = t.craft {
                    ForEach(c.inputs.entries, id: \.key) { i in link(i.key, "× \(i.qty)") }
                    if c.gold > 0 { GoldLabel(c.gold) }
                }
            }
        }
        let recipes = content.recipes.filter { $0.station == eq.key }
        if !recipes.isEmpty {
            GameSection("Recipes") {
                ForEach(recipes) { r in link(r.outputs.entries.first?.key ?? r.key) }
            }
        }
    }

    @ViewBuilder
    private func monsterSections(_ m: MonsterDef) -> some View {
        GameSection {
            StatRow(label: String(localized: "Level"), value: "\(m.level)")
            StatRow(label: String(localized: "XP"), value: "\(m.xp)")
            ForEach(content.statNames.filter { m.stats[$0] != nil }, id: \.self) { s in
                StatRow(label: s.replacingOccurrences(of: "_", with: " ").capitalized, value: Format.stat(m.stats[s] ?? 0))
            }
        }
        if let loot = content.lootTables.first(where: { $0.key == m.loot }), !loot.drops.isEmpty {
            GameSection("Drops") {
                ForEach(loot.drops, id: \.item) { d in link(d.item, Format.percent(d.chance)) }
            }
        }
        let biomes = EncyclopediaLogic.biomes(of: m.key, content: content)
        if !biomes.isEmpty {
            GameSection("Found in") { ForEach(biomes, id: \.self) { link($0) } }
        }
    }

    @ViewBuilder
    private func biomeSections() -> some View {
        GameSection("Monsters") {
            ForEach(EncyclopediaLogic.monsters(in: key, content: content), id: \.self) { link($0) }
        }
    }
}
