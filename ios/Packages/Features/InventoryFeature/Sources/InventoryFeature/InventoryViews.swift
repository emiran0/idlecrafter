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
    public typealias Group = ItemGroup

    /// Non-empty stacks by category (content order), then by name.
    public static func groups(_ snapshot: PlayerSnapshot, content: ContentStore) -> [Group] {
        ItemGroups.groups(snapshot, content: content)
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
    let onDone: (() -> Void)?
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @State private var selected: String?
    @State private var search = ""

    /// `onDone`: closes the sheet it is in; `nil` when pushed (a back button instead).
    public init(runner: ActionRunner, routes: InventoryRoutes, onDone: (() -> Void)? = nil) {
        self.runner = runner
        self.routes = routes
        self.onDone = onDone
    }

    public var body: some View {
        GameScreen(Text("Inventory"), back: onDone == nil) {
            if let onDone { Button("Done", action: onDone).buttonStyle(.game()) }
        } content: {
            SearchField("Search items", text: $search)
            if let snap = store.snapshot {
                let groups = InventoryLogic.groups(snap, content: content)
                if groups.isEmpty {
                    EmptyState("Your bags are empty", glyph: .bag, message: "Start a producer in Skills.")
                }
                ForEach(groups) { g in
                    let items = g.items.filter { search.isEmpty || content.name($0.key).localizedCaseInsensitiveContains(search) }
                    if !items.isEmpty {
                        GameSection(text: Text(verbatim: g.category.isEmpty ? "—" : content.name(g.category))) {
                            LazyVGrid(columns: [GridItem(.adaptive(minimum: 76), spacing: 8, alignment: .top)], spacing: 12) {
                                ForEach(items, id: \.key) { item in
                                    Button { selected = item.key } label: { ItemSlot(key: item.key, qty: item.qty) }
                                        .buttonStyle(.card)
                                        .accessibilityIdentifier("inventory.item.\(item.key)")
                                        .tutorialHighlight("sell_items", "use_items", subjects: [item.key])
                                }
                            }
                        }
                    }
                }
                let gear = snap.instances.sorted { ($0.key, $0.id) < ($1.key, $1.id) }
                if !gear.isEmpty && search.isEmpty {
                    GameSection("Equipment") {
                        ForEach(gear, id: \.id) { inst in
                            InstanceRow(instance: inst, snapshot: snap) { routes.listOnMarket(nil, inst.id) }
                        }
                    }
                }
            } else {
                LoadingRows()
            }
        }
        .refreshable { await store.sync() }
        .sheet(item: Binding(get: { selected.map(ItemKey.init) }, set: { selected = $0?.id })) { k in
            ItemSheet(key: k.id, runner: runner, routes: routes).gameSheet([.medium, .large])
        }
    }
}

private struct ItemKey: Identifiable {
    let id: String
}

/// A slot of the bag: icon, count, name.
struct ItemSlot: View {
    let key: String
    let qty: Int64
    @Environment(ContentStore.self) private var content

    var body: some View {
        VStack(spacing: 4) {
            ItemTile(key: key, qty: qty, size: 52)
            Text(verbatim: content.name(key))
                .font(.game(.caption))
                .foregroundStyle(Palette.textSecondary)
                .multilineTextAlignment(.center)
                .lineLimit(2)
        }
        .frame(maxWidth: .infinity)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: content.name(key)))
        .accessibilityValue(Text(verbatim: Format.number(qty)))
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
            ItemTile(key: instance.key, size: 36)
            VStack(alignment: .leading) {
                Text(verbatim: content.name(instance.key))
                Text(instance.upgradeLevel > 0 ? "Tier \(instance.tier) · +\(instance.upgradeLevel)" : "Tier \(instance.tier)")
                    .font(.game(.caption)).foregroundStyle(Palette.textSecondary)
            }
            Spacer(minLength: 0)
            if tradable {
                Button("Sell", action: onList)
                    .buttonStyle(.game())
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
        let have = store.snapshot?.qty(key) ?? 0
        let item = content.item(key)
        GameScreen(Text(verbatim: content.name(key))) {
            if let snap = store.snapshot { Purse(snap.gold) }
            Button("Close") { dismiss() }.buttonStyle(.game())
        } content: {
            HStack(alignment: .top, spacing: 14) {
                ItemTile(key: key, qty: have, size: 72)
                VStack(alignment: .leading, spacing: 10) {
                    if let item, !item.description.isEmpty {
                        Text(verbatim: item.description).font(.game(.callout))
                    }
                    Button("More info") { routes.showInfo(key) }.buttonStyle(.game())
                }
            }
            .panel()
            if let notice { NoticeBanner(verbatim: notice) }
            if let error = runner.error { ErrorBanner(error) }

            if let c = content.consumable(key), have > 0, let snap = store.snapshot {
                GameSection("Use") {
                    QuantityField("Quantity", value: $useQty, in: 1...max(have, 1))
                        .accessibilityIdentifier("item.useQty")
                    if c.energy > 0 {
                        let p = InventoryLogic.eatPreview(energyPer: c.energy, qty: useQty, energy: snap.energy, max: snap.energyMax)
                        Text("+\(p.gain) energy").foregroundStyle(Palette.energy)
                        if p.wasted > 0 {
                            Text("\(p.wasted) energy would be wasted (over the maximum)").font(.game(.caption)).foregroundStyle(Palette.warning)
                        }
                    }
                    Button {
                        let used = useQty
                        Task {
                            if let r = await runner.run("use.\(key)", { try await $0.use(item: key, qty: used) }) {
                                let wasted = InventoryLogic.wasted(in: GameEvent.decode(r.events))
                                notice = wasted > 0
                                    ? String(localized: "Used \(used). \(wasted) energy was over the maximum.")
                                    : String(localized: "Used \(used).")
                                useQty = 1
                            }
                        }
                    } label: {
                        GlyphLabel(c.energy > 0 ? "Eat" : "Use", c.energy > 0 ? .meal : .star)
                    }
                    .buttonStyle(.game(.primary, wide: true))
                    .disabled(runner.isBusy("use.\(key)"))
                    .accessibilityIdentifier("item.use")
                    .tutorialHighlight("use_items", subjects: [key])
                }
            }
            if let item, item.isTradable, have > 0 {
                SellSection(item: item, have: have, qty: $sellQty, notice: $notice, runner: runner) {
                    dismiss()
                    routes.listOnMarket(key, nil)
                }
            }
            if let item, item.untradable {
                Text("Quest material: it can't be traded or sold.").font(.game(.caption)).foregroundStyle(Palette.textSecondary)
            }
        }
        .onChange(of: store.snapshot?.qty(key)) { _, new in
            let have = new ?? 0
            sellQty = min(sellQty, max(have, 1))
            useQty = min(useQty, max(have, 1))
        }
    }
}

private struct SellSection: View {
    let item: ItemDef
    let have: Int64
    @Binding var qty: Int64
    @Binding var notice: String?
    let runner: ActionRunner
    let onList: () -> Void
    @Environment(ContentStore.self) private var content
    @Environment(Juice.self) private var juice: Juice?
    @State private var center = CGPoint.zero

    var body: some View {
        GameSection("Sell to the game") {
            QuantityField("Quantity", value: $qty, in: 1...max(have, 1))
                .accessibilityIdentifier("item.sellQty")
            Text("About \(InventoryLogic.saleEstimate(item, qty: qty, multiplier: content.quickSellMultiplier)) gold")
                .foregroundStyle(Palette.textSecondary)
            Button {
                let (from, sold) = (center, qty)
                Task {
                    if await runner.run("sell.\(item.key)", { try await $0.sell(item: item.key, qty: sold) }) != nil {
                        notice = String(localized: "Sold \(sold).")
                        qty = 1
                        juice?.payOut(from: from, count: 6)
                    }
                }
            } label: {
                GlyphLabel("Quick-sell", .coin)
            }
            .buttonStyle(.game(.primary, wide: true))
            .tracksCenter($center)
            .disabled(runner.isBusy("sell.\(item.key)"))
            .accessibilityIdentifier("item.sell")
            .tutorialHighlight("sell_items", subjects: [item.key])
            Button(action: onList) { GlyphLabel("List on the market", .market) }
                .buttonStyle(.game(wide: true))
        }
    }
}
