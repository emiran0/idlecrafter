import DesignSystem
import GameContent
import GameState
import SwiftUI

/// Where an inventory row can lead outside this feature (routes owned by the app, IOS §2).
public struct InventoryRoutes {
    public var listOnMarket: (_ item: String?, _ instance: Int64?) -> Void
    public var showInfo: (_ key: String) -> Void

    public init(listOnMarket: @escaping (String?, Int64?) -> Void, showInfo: @escaping (String) -> Void) {
        self.listOnMarket = listOnMarket
        self.showInfo = showInfo
    }
}

/// Inventory grouping and sale/eat previews (display only; the server decides).
@MainActor
public enum InventoryLogic {
    public struct Group: Identifiable, Equatable {
        public let category: String
        public let items: [(key: String, qty: Int64)]
        public var id: String { category }
        public static func == (a: Group, b: Group) -> Bool {
            a.category == b.category && a.items.map(\.key) == b.items.map(\.key) && a.items.map(\.qty) == b.items.map(\.qty)
        }
    }

    /// Non-empty stacks by category (content order), then by name.
    public static func groups(_ snapshot: PlayerSnapshot, content: ContentStore) -> [Group] {
        let held = snapshot.inventory.filter { $0.value > 0 }
        let order = content.categories.map(\.key)
        let byCat = Dictionary(grouping: held.keys) { content.categoryOf($0) }
        return byCat.keys.sorted { (order.firstIndex(of: $0) ?? .max, $0) < (order.firstIndex(of: $1) ?? .max, $1) }
            .map { cat in
                Group(
                    category: cat,
                    items: (byCat[cat] ?? []).sorted { content.name($0) < content.name($1) }.map { ($0, held[$0] ?? 0) })
            }
    }

    /// Roughly what a quick-sale pays (`gold_value × quick_sell_mult`, GAME_DESIGN §11).
    public static func saleEstimate(_ item: ItemDef, qty: Int64, multiplier: Double) -> Int64 {
        Int64((Double(item.goldValue) * multiplier).rounded(.down)) * qty
    }

    /// Energy eating `qty` would restore, and how much would be over the maximum.
    public static func eatPreview(energyPer: Int64, qty: Int64, energy: Int, max: Int) -> (gain: Int64, wasted: Int64) {
        let total = energyPer * qty
        let room = Int64(Swift.max(max - energy, 0))
        return (Swift.min(total, room), Swift.max(total - room, 0))
    }

    /// `energy_changed.wasted` from a use response, if any.
    public static func wasted(in events: [GameEvent]) -> Int64 {
        events.filter { $0.type == "energy_changed" }.map { $0.int("wasted") }.reduce(0, +)
    }
}

public struct InventoryView: View {
    let runner: ActionRunner
    let routes: InventoryRoutes
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @State private var selected: String?
    @State private var search = ""

    public init(runner: ActionRunner, routes: InventoryRoutes) {
        self.runner = runner
        self.routes = routes
    }

    public var body: some View {
        List {
            if let snap = store.snapshot {
                let groups = InventoryLogic.groups(snap, content: content)
                if groups.isEmpty {
                    EmptyState("Your bags are empty", systemImage: "bag", message: "Start a producer in Skills.")
                }
                ForEach(groups) { g in
                    let items = g.items.filter { search.isEmpty || content.name($0.key).localizedCaseInsensitiveContains(search) }
                    if !items.isEmpty {
                        Section {
                            ForEach(items, id: \.key) { item in
                                Button { selected = item.key } label: { ItemRow(key: item.key, qty: item.qty) }
                                    .buttonStyle(.plain)
                                    .accessibilityIdentifier("inventory.item.\(item.key)")
                                    .tutorialHighlight("sell_items", "use_items", subjects: [item.key])
                            }
                        } header: {
                            Text(verbatim: g.category.isEmpty ? "—" : content.name(g.category))
                                .foregroundStyle(CategoryColor.color(for: g.category))
                        }
                    }
                }
                let gear = snap.instances.sorted { ($0.key, $0.id) < ($1.key, $1.id) }
                if !gear.isEmpty && search.isEmpty {
                    Section("Equipment") {
                        ForEach(gear, id: \.id) { inst in
                            InstanceRow(instance: inst, snapshot: snap) { routes.listOnMarket(nil, inst.id) }
                        }
                    }
                }
            } else {
                LoadingRows()
            }
        }
        .searchable(text: $search, prompt: Text("Search items"))
        .navigationTitle(Text("Inventory"))
        .refreshable { await store.sync() }
        .sheet(item: Binding(get: { selected.map(ItemKey.init) }, set: { selected = $0?.id })) { k in
            ItemSheet(key: k.id, runner: runner, routes: routes)
        }
    }
}

private struct ItemKey: Identifiable {
    let id: String
}

struct ItemRow: View {
    let key: String
    let qty: Int64
    @Environment(ContentStore.self) private var content

    var body: some View {
        HStack(spacing: 12) {
            ItemTile(key: key, size: 32)
            Text(verbatim: content.name(key)).foregroundStyle(Palette.textPrimary)
            Spacer()
            Text(verbatim: Format.number(qty)).monospacedDigit().foregroundStyle(Palette.textSecondary)
        }
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

struct InstanceRow: View {
    let instance: InstanceView
    let snapshot: PlayerSnapshot
    let onList: () -> Void
    @Environment(ContentStore.self) private var content

    var body: some View {
        let idle = snapshot.isIdle(instance, now: snapshot.serverNow())
        let tradable = content.equipment(instance.key)?.untradable == false
        HStack(spacing: 12) {
            PixelIcon(key: instance.key, size: 32)
            VStack(alignment: .leading) {
                Text(verbatim: content.name(instance.key))
                Text(instance.upgradeLevel > 0 ? "Tier \(instance.tier) · +\(instance.upgradeLevel)" : "Tier \(instance.tier)")
                    .font(.caption).foregroundStyle(Palette.textSecondary)
            }
            Spacer()
            if tradable {
                Button("Sell", action: onList)
                    .buttonStyle(.bordered)
                    .disabled(!idle)
                    .accessibilityLabel(Text("List \(content.name(instance.key)) on the market"))
            }
        }
    }
}

/// An item: details, quick-sell, use/eat, list on the market.
struct ItemSheet: View {
    let key: String
    let runner: ActionRunner
    let routes: InventoryRoutes
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @Environment(\.dismiss) private var dismiss
    @State private var sellQty: Int64 = 1
    @State private var useQty: Int64 = 1
    @State private var notice: String?

    var body: some View {
        NavigationStack {
            Form {
                let have = store.snapshot?.qty(key) ?? 0
                let item = content.item(key)
                Section {
                    HStack(spacing: 16) {
                        ItemTile(key: key, qty: have, size: 64)
                        VStack(alignment: .leading, spacing: 4) {
                            Text(verbatim: content.name(key)).font(Typography.display(20, relativeTo: .title3))
                            if let item, !item.description.isEmpty {
                                Text(verbatim: item.description).font(.callout).foregroundStyle(Palette.textSecondary)
                            }
                        }
                    }
                    Button("More info") { routes.showInfo(key) }
                }
                if let notice { NoticeBannerText(text: notice) }
                if let error = runner.error { ErrorBanner(error) }

                if let c = content.consumable(key), have > 0, let snap = store.snapshot {
                    Section("Use") {
                        Stepper(value: $useQty, in: 1...max(have, 1)) { Text("Quantity: \(useQty)") }
                        if c.energy > 0 {
                            let p = InventoryLogic.eatPreview(energyPer: c.energy, qty: useQty, energy: snap.energy, max: snap.energyMax)
                            Text("+\(p.gain) energy").foregroundStyle(Palette.energy)
                            if p.wasted > 0 {
                                Text("\(p.wasted) energy would be wasted (over the maximum)").font(.caption).foregroundStyle(Palette.warning)
                            }
                        }
                        Button {
                            Task {
                                if let r = await runner.run("use.\(key)", { try await $0.use(item: key, qty: useQty) }) {
                                    let wasted = InventoryLogic.wasted(in: GameEvent.decode(r.events))
                                    notice = wasted > 0
                                        ? String(localized: "Used \(useQty). \(wasted) energy was over the maximum.")
                                        : String(localized: "Used \(useQty).")
                                    useQty = 1
                                }
                            }
                        } label: {
                            Label(c.energy > 0 ? "Eat" : "Use", systemImage: c.energy > 0 ? "fork.knife" : "sparkles")
                        }
                        .disabled(runner.isBusy("use.\(key)"))
                        .accessibilityIdentifier("item.use")
                        .tutorialHighlight("use_items", subjects: [key])
                    }
                }
                if let item, !item.untradable, have > 0 {
                    Section("Sell to the game") {
                        Stepper(value: $sellQty, in: 1...max(have, 1)) { Text("Quantity: \(sellQty)") }
                        Text("About \(InventoryLogic.saleEstimate(item, qty: sellQty, multiplier: content.quickSellMultiplier)) gold")
                            .foregroundStyle(Palette.textSecondary)
                        Button {
                            Task {
                                if await runner.run("sell.\(key)", { try await $0.sell(item: key, qty: sellQty) }) != nil {
                                    notice = String(localized: "Sold \(sellQty).")
                                    sellQty = 1
                                }
                            }
                        } label: {
                            Label("Quick-sell", systemImage: "dollarsign.circle")
                        }
                        .disabled(runner.isBusy("sell.\(key)"))
                        .accessibilityIdentifier("item.sell")
                        .tutorialHighlight("sell_items", subjects: [key])
                        Button {
                            dismiss()
                            routes.listOnMarket(key, nil)
                        } label: {
                            Label("List on the market", systemImage: "storefront")
                        }
                    }
                }
                if let item, item.untradable {
                    Text("Quest material: it can't be traded or sold.").font(.caption).foregroundStyle(Palette.textSecondary)
                }
            }
            .navigationTitle(Text(verbatim: content.name(key)))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
            }
            .onChange(of: store.snapshot?.qty(key)) { _, new in
                let have = new ?? 0
                sellQty = min(sellQty, max(have, 1))
                useQty = min(useQty, max(have, 1))
            }
        }
        .presentationDetents([.medium, .large])
    }
}

struct NoticeBannerText: View {
    let text: String

    var body: some View {
        Label { Text(verbatim: text) } icon: { Image(systemName: "checkmark.circle.fill") }
            .font(.callout)
            .foregroundStyle(Palette.success)
    }
}
