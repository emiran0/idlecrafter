import APIClient
import Charts
import Core
import DesignSystem
import GameContent
import GameState
import SwiftUI

/// The Market tab (DESIGN_UI §4): browse and search, item price history, buy, list, mine.
public struct MarketView: View {
    @Bindable var model: MarketModel
    let myUserID: String?
    let onVerifyEmail: () -> Void
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @State private var path: [String] = []
    @State private var tab = 0
    @State private var search = ""
    @State private var buying: BrowseEntry?
    @State private var picking = false
    @State private var picked: ListingDraft?

    /// `myUserID` tells the player's own listings apart: those can be managed, not bought.
    public init(model: MarketModel, myUserID: String?, onVerifyEmail: @escaping () -> Void) {
        self.model = model
        self.myUserID = myUserID
        self.onVerifyEmail = onVerifyEmail
    }

    public var body: some View {
        NavigationStack(path: $path) {
            GameScreen(Text("Market"), spacing: 12) {
                if let snap = store.snapshot { Purse(snap.gold) }
                GlyphButton("New listing", .plus) { picking = true }
                    .accessibilityIdentifier("market.newListing")
            } content: {
                NotchedPicker(selection: $tab, [.init(0, "Browse"), .init(1, "My listings")])
                    .accessibilityIdentifier("market.tabs")
                if let n = model.notice { NoticeBanner(verbatim: n) }
                if let e = model.error {
                    ErrorBanner(e)
                    if model.needsVerifiedEmail {
                        Button("Verify your email", action: onVerifyEmail).buttonStyle(.game(wide: true))
                    }
                }
                if tab == 0 { browse } else { mine }
            }
            .navigationDestination(for: String.self) { item in
                ItemMarketScreen(item: item, model: model, isMine: isMine, open: open)
            }
            .pullToRefresh {
                await model.load()
                await model.loadMine()
            }
            .task {
                if model.loaded {
                    await model.changedElsewhere()
                } else {
                    await model.load()
                    await model.loadMine(quiet: true)
                }
            }
            .sheet(item: $buying) { entry in BuySheet(entry: entry, model: model).gameSheet([.medium, .large]) }
            .sheet(item: $model.draft) { d in CreateListingSheet(draft: d, model: model).gameSheet([.medium, .large]) }
            // One sheet at a time: the picker closes, then the listing form opens.
            .sheet(isPresented: $picking, onDismiss: {
                if let d = picked {
                    picked = nil
                    model.draft = d
                }
            }) {
                NewListingPicker { picked = $0 }.gameSheet([.medium, .large])
            }
        }
        .popsToRoot { path = [] }
    }

    private var suggestions: [ItemDef] {
        guard !search.isEmpty else { return [] }
        return content.items.filter { !$0.untradable && $0.name.localizedCaseInsensitiveContains(search) }.prefix(8).map { $0 }
    }

    private func isMine(_ e: BrowseEntry) -> Bool { e.sellerId.lowercased() == myUserID }

    /// Someone else's listing can be bought; the player's own is found under "My listings".
    private func open(_ e: BrowseEntry) {
        if isMine(e) {
            path = []
            tab = 1
        } else {
            buying = e
        }
    }

    private func filter(by item: String?) {
        model.filter = item
        search = ""
        Task { await model.load() }
    }

    @ViewBuilder
    private var browse: some View {
        SearchField("Search items", text: $search)
        if !suggestions.isEmpty {
            GameSection(style: .well) {
                ForEach(suggestions, id: \.key) { item in
                    Button { filter(by: item.key) } label: {
                        HStack(spacing: 10) {
                            PixelIcon(key: item.key, size: 28).accessibilityHidden(true)
                            Text(verbatim: item.name)
                            Spacer(minLength: 0)
                        }
                        .frame(minHeight: 40)
                    }
                    .buttonStyle(.card)
                }
            }
        }
        if let f = model.filter {
            HStack(spacing: 8) {
                NavigationLink(value: f) {
                    HStack(spacing: 10) {
                        PixelIcon(key: f, size: 26).accessibilityHidden(true)
                        Text("Price history: \(content.name(f))")
                    }
                }
                .buttonStyle(.game(wide: true))
                GlyphButton("Clear filter", .close) { filter(by: nil) }
            }
        }
        SectionPlate(model.filter == nil ? "Cheapest listings" : "Listings")
        if !model.loaded && model.error == nil { LoadingRows() }
        if model.loaded && model.listings.isEmpty {
            EmptyState("Nothing for sale", glyph: .market, message: "List something from your inventory.")
        }
        ForEach(model.listings, id: \.id) { e in
            Button { open(e) } label: { ListingRow(entry: e, isMine: isMine(e)) }
                .buttonStyle(.card)
                .task { if e.id == model.listings.last?.id { await model.loadMore() } }
        }
    }

    @ViewBuilder
    private var mine: some View {
        GameSection("Active") {
            if model.mine.listings.isEmpty {
                Text("No active listings").foregroundStyle(Palette.textSecondary)
            }
            ForEach(model.mine.listings, id: \.id) { l in
                HStack(spacing: 12) {
                    ItemTile(key: l.item, size: 36)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: content.name(l.item))
                        // The relative time would count up again once the listing has ended.
                        TimelineView(TurnoverSchedule(next: l.expiresAt)) { ctx in
                            Group {
                                if l.expiresAt > ctx.date {
                                    Text("\(l.qtyRemaining)/\(l.qtyTotal) left · ends \(l.expiresAt, style: .relative)")
                                } else {
                                    Text("\(l.qtyRemaining)/\(l.qtyTotal) left · ended")
                                }
                            }
                            .font(.game(.caption)).foregroundStyle(Palette.textSecondary)
                        }
                        GoldLabel(l.unitPrice, compact: true)
                    }
                    .accessibilityElement(children: .combine)
                    Spacer(minLength: 0)
                    Button("Cancel") { Task { await model.cancel(l) } }
                        .buttonStyle(.game())
                        .accessibilityLabel(Text("Cancel listing"))
                }
            }
        }
        GameSection("Recent trades") {
            if model.mine.trades.isEmpty {
                Text("No trades yet").foregroundStyle(Palette.textSecondary)
            }
            ForEach(model.mine.trades, id: \.value1.id) { t in
                HStack(spacing: 12) {
                    ItemTile(key: t.value1.item, size: 32)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(t.value2.role == "seller" ? "Sold \(t.value1.qty) \(content.name(t.value1.item))" : "Bought \(t.value1.qty) \(content.name(t.value1.item))")
                        Text(t.value1.createdAt, style: .relative).font(.game(.caption)).foregroundStyle(Palette.textSecondary)
                    }
                    Spacer(minLength: 0)
                    VStack(alignment: .trailing) {
                        GoldLabel(t.value2.role == "seller" ? t.value1.proceeds : t.value1.total, compact: true)
                        if t.value2.role == "seller" && !t.value2.paidOut {
                            Text("Pending").font(.game(.caption)).foregroundStyle(Palette.warning)
                        }
                    }
                }
                .accessibilityElement(children: .combine)
            }
        }
    }
}

struct ListingRow: View {
    let entry: BrowseEntry
    let isMine: Bool
    @Environment(ContentStore.self) private var content

    var body: some View {
        HStack(spacing: 12) {
            ItemTile(key: entry.item, qty: entry.instance == nil ? entry.qtyRemaining : nil, size: 44)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: content.name(entry.item)).font(Typography.display(16, relativeTo: .headline))
                HStack(spacing: 4) {
                    if let i = entry.instance.map(JSONValue.init) {
                        Text("Tier \(i["tier"]?.int64Value ?? 1) +\(i["upgrade_level"]?.int64Value ?? 0)")
                    }
                    if isMine {
                        Text("Your listing").foregroundStyle(Palette.accentLight)
                    } else {
                        Text(verbatim: entry.seller)
                    }
                }
                .font(.game(.caption)).foregroundStyle(Palette.textSecondary)
            }
            Spacer(minLength: 0)
            GoldLabel(entry.unitPrice, compact: true)
        }
        .panel(padding: 10)
        .accessibilityElement(children: .combine)
    }
}

/// One item: price history chart (Swift Charts) and its listings.
struct ItemMarketScreen: View {
    let item: String
    let model: MarketModel
    let isMine: (BrowseEntry) -> Bool
    let open: (BrowseEntry) -> Void
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content

    var body: some View {
        GameScreen(Text(verbatim: content.name(item)), back: true, spacing: 12) {
            GameSection("Last 90 days") {
                if let days = model.history[item] {
                    if days.isEmpty {
                        Text("No trades yet").foregroundStyle(Palette.textSecondary)
                    } else {
                        PriceChart(days: days)
                    }
                } else {
                    WorkingDots(color: Palette.accent)
                }
            }
            SectionPlate("Listings")
            ForEach(model.listings.filter { $0.item == item }, id: \.id) { e in
                Button { open(e) } label: { ListingRow(entry: e, isMine: isMine(e)) }
                    .buttonStyle(.card)
            }
            if let def = content.item(item), !def.untradable, (store.snapshot?.qty(item) ?? 0) > 0 {
                Button {
                    model.draft = ListingDraft(item: item, instance: nil)
                } label: {
                    GlyphLabel("Sell yours", .coin)
                }
                .buttonStyle(.game(wide: true))
            }
        }
        .task { await model.loadHistory(item) }
    }
}

/// Daily average line, min–max band and volume (DESIGN_UI §5 `PriceChart`).
struct PriceChart: View {
    let days: [PriceDay]

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Chart(days, id: \.day) { d in
                AreaMark(x: .value("Day", d.day, unit: .day), yStart: .value("Low", Double(d.minPrice)), yEnd: .value("High", Double(d.maxPrice)))
                    .foregroundStyle(Palette.energy.opacity(0.2))
                LineMark(x: .value("Day", d.day, unit: .day), y: .value("Average", Double(d.avgPrice)))
                    .foregroundStyle(Palette.energy)
                    .interpolationMethod(.stepCenter)
            }
            .chartYAxisLabel { Text("Gold") }
            .frame(height: 180)
            .accessibilityLabel(Text("Average price by day, with the daily low and high"))
            Chart(days, id: \.day) { d in
                BarMark(x: .value("Day", d.day, unit: .day), y: .value("Volume", Double(d.volume)))
                    .foregroundStyle(Palette.accent.opacity(0.8))
            }
            .chartYAxisLabel { Text("Sold") }
            .frame(height: 80)
            .accessibilityLabel(Text("Quantity sold by day"))
        }
        .chartXAxis { AxisMarks { AxisGridLine().foregroundStyle(Palette.woodLight.opacity(0.4)); AxisValueLabel().foregroundStyle(Palette.textSecondary) } }
        .chartYAxis { AxisMarks { AxisGridLine().foregroundStyle(Palette.woodLight.opacity(0.4)); AxisValueLabel().foregroundStyle(Palette.textSecondary) } }
        .font(.game(.caption))
        .foregroundStyle(Palette.textSecondary)
    }
}

struct BuySheet: View {
    let entry: BrowseEntry
    let model: MarketModel
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @Environment(\.dismiss) private var dismiss
    @State private var qty: Int64 = 1

    private var canPay: Bool {
        let (total, overflow) = entry.unitPrice.multipliedReportingOverflow(by: qty)
        return !overflow && (store.snapshot?.gold ?? 0) >= total
    }

    var body: some View {
        GameScreen(Text("Buy")) {
            Button("Close") { dismiss() }.buttonStyle(.game())
        } content: {
            HStack(spacing: 12) {
                ItemTile(key: entry.item, size: 56)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: content.name(entry.item)).font(Typography.display(18, relativeTo: .headline))
                    Text("Sold by \(entry.seller)").font(.game(.caption)).foregroundStyle(Palette.textSecondary)
                }
            }
            .panel()
            GameSection {
                if entry.instance == nil {
                    QuantityField("Quantity", value: $qty, in: 1...max(entry.qtyRemaining, 1))
                        .accessibilityIdentifier("market.buyQty")
                }
                let (total, overflow) = entry.unitPrice.multipliedReportingOverflow(by: qty)
                HStack {
                    Text("Total")
                    Spacer()
                    GoldLabel(overflow ? .max : total)
                }
                if let gold = store.snapshot?.gold {
                    Text("You have \(Format.number(gold)) gold").font(.game(.caption))
                        .foregroundStyle(gold >= total ? Palette.textSecondary : Palette.danger)
                }
            }
            if let e = model.error { ErrorBanner(e) }
        }
        .bottomShelf {
            PrimaryButton("Buy", glyph: .coin, isLoading: model.isBusy("buy.\(entry.id)")) {
                Task { if await model.buy(entry, qty: qty) { dismiss() } }
            }
            .disabled(!canPay)
            .accessibilityIdentifier("market.buy")
        }
        .onAppear { model.error = nil }
    }
}

struct CreateListingSheet: View {
    let draft: ListingDraft
    let model: MarketModel
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @Environment(\.dismiss) private var dismiss
    @State private var qty: Int64 = 1
    @State private var price: Int64?

    var body: some View {
        let key = key(of: draft)
        let have = draft.instance == nil ? (store.snapshot?.qty(key) ?? 0) : 1
        GameScreen(Text("Sell on the market")) {
            Button("Close") { dismiss() }.buttonStyle(.game())
        } content: {
            HStack(spacing: 12) {
                ItemTile(key: key, qty: draft.instance == nil ? have : nil, size: 56)
                Text(verbatim: content.name(key)).font(Typography.display(18, relativeTo: .headline))
            }
            .panel()
            GameSection {
                if draft.instance == nil {
                    QuantityField("Quantity", value: $qty, in: 1...max(have, 1))
                        .accessibilityIdentifier("market.listQty")
                }
                TextField("Price per unit", value: $price, format: .number, prompt: Text("Price per unit").foregroundStyle(Palette.placeholder))
                    .keyboardType(.numberPad)
                    .fieldStyle()
                    .accessibilityIdentifier("market.price")
                if let price, price > 0 {
                    let (total, overflow) = price.multipliedReportingOverflow(by: qty)
                    if !overflow {
                        Text("You get \(Format.number(MarketModel.proceeds(total: total, feePct: content.marketFeePct))) gold after the \(content.marketFeePct)% fee")
                            .font(.game(.caption)).foregroundStyle(Palette.textSecondary)
                    }
                }
                Text("Listed for \(content.listingHours) hours. Items are held until they sell; cancel any time.")
                    .font(.game(.caption)).foregroundStyle(Palette.textSecondary)
            }
            if let e = model.error { ErrorBanner(e) }
        }
        .bottomShelf {
            PrimaryButton("List", glyph: .market, isLoading: model.isBusy("create")) {
                guard let price else { return }
                Task { if await model.create(draft, qty: qty, unitPrice: price) { dismiss() } }
            }
            .disabled((price ?? 0) <= 0 || (price ?? 0) > content.maxUnitPrice || have < 1)
            .accessibilityIdentifier("market.list")
        }
        .onAppear { model.error = nil }
        .task { await model.loadHistory(key) }
        .onChange(of: model.history[key]) { _, days in
            if price == nil, let last = days?.last { price = last.avgPrice }
        }
    }

    private func key(of d: ListingDraft) -> String {
        d.item ?? d.instance.flatMap { store.snapshot?.instance($0)?.key } ?? ""
    }
}

/// What can go on the market right now: tradable stacks and idle, tradable equipment.
@MainActor
package enum Listable {
    package static func items(_ snapshot: PlayerSnapshot, content: ContentStore) -> [ItemGroup.Stack] {
        ItemGroups.groups(snapshot, content: content)
            .flatMap(\.items)
            .filter { content.item($0.key)?.isTradable == true }
    }

    package static func instances(_ snapshot: PlayerSnapshot, content: ContentStore, now: Date) -> [InstanceView] {
        snapshot.instances
            .filter { snapshot.isIdle($0, now: now) && content.equipment($0.key)?.untradable == false }
            .sorted { (content.name($0.key), $0.id) < (content.name($1.key), $1.id) }
    }
}

/// "New listing" from the Market tab: pick a stack or an idle instance, then the usual form.
struct NewListingPicker: View {
    let onPick: (ListingDraft) -> Void
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        GameScreen(Text("New listing")) {
            Button("Cancel") { dismiss() }.buttonStyle(.game())
        } content: {
            if let snap = store.snapshot {
                let items = Listable.items(snap, content: content)
                let gear = Listable.instances(snap, content: content, now: snap.serverNow())
                if items.isEmpty && gear.isEmpty {
                    EmptyState("Nothing to sell", glyph: .coin, message: "Tradable items and idle equipment show up here.")
                }
                if !items.isEmpty {
                    GameSection("Items") {
                        ForEach(items, id: \.key) { item in
                            pickRow(key: item.key, detail: Format.number(item.qty)) {
                                ListingDraft(item: item.key, instance: nil)
                            }
                            .accessibilityIdentifier("market.pick.\(item.key)")
                        }
                    }
                }
                if !gear.isEmpty {
                    GameSection("Equipment") {
                        ForEach(gear, id: \.id) { inst in
                            pickRow(key: inst.key, detail: String(localized: "Tier \(inst.tier)")) {
                                ListingDraft(item: nil, instance: inst.id)
                            }
                        }
                    }
                }
            }
        }
    }

    private func pickRow(key: String, detail: String, draft: @escaping () -> ListingDraft) -> some View {
        Button {
            onPick(draft())
            dismiss()
        } label: {
            HStack(spacing: 12) {
                ItemTile(key: key, size: 32)
                Text(verbatim: content.name(key))
                Spacer(minLength: 0)
                Text(verbatim: detail).font(.digits(.callout)).foregroundStyle(Palette.textSecondary)
            }
        }
        .buttonStyle(.card)
        .accessibilityElement(children: .combine)
    }
}
