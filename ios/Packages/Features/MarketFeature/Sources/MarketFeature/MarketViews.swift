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
    let onVerifyEmail: () -> Void
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @State private var tab = 0
    @State private var buying: BrowseEntry?
    @State private var picking = false
    @State private var picked: ListingDraft?

    public init(model: MarketModel, onVerifyEmail: @escaping () -> Void) {
        self.model = model
        self.onVerifyEmail = onVerifyEmail
    }

    public var body: some View {
        NavigationStack {
            List {
                Picker("Section", selection: $tab) {
                    Text("Browse").tag(0)
                    Text("My listings").tag(1)
                }
                .pickerStyle(.segmented)
                .listRowBackground(Color.clear)
                .accessibilityIdentifier("market.tabs")

                if let n = model.notice {
                    Label { Text(verbatim: n) } icon: { Image(systemName: "checkmark.circle") }.foregroundStyle(Palette.success)
                }
                if let e = model.error {
                    ErrorBanner(e)
                    if model.needsVerifiedEmail {
                        Button("Verify your email", action: onVerifyEmail)
                    }
                }
                if tab == 0 { browse } else { mine }
            }
            .navigationTitle(Text("Market"))
            .navigationDestination(for: String.self) { item in
                ItemMarketScreen(item: item, model: model, buying: $buying)
            }
            .searchable(text: Binding(get: { searchText }, set: { searchText = $0 }), prompt: Text("Search items"))
            .searchSuggestions {
                ForEach(suggestions, id: \.key) { item in
                    Button {
                        model.filter = item.key
                        searchText = ""
                        Task { await model.load() }
                    } label: {
                        Label { Text(verbatim: item.name) } icon: { PixelIcon(key: item.key, size: 20) }
                    }
                }
            }
            .refreshable {
                await model.load()
                await model.loadMine()
            }
            .task {
                if !model.loaded { await model.load() }
                await model.loadMine()
            }
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button { picking = true } label: { Label("New listing", systemImage: "plus") }
                        .accessibilityIdentifier("market.newListing")
                }
            }
            .sheet(item: $buying) { entry in BuySheet(entry: entry, model: model) }
            .sheet(item: $model.draft) { d in CreateListingSheet(draft: d, model: model) }
            // One sheet at a time: the picker closes, then the listing form opens.
            .sheet(isPresented: $picking, onDismiss: {
                if let d = picked {
                    picked = nil
                    model.draft = d
                }
            }) {
                NewListingPicker { picked = $0 }
            }
        }
    }

    @State private var searchText = ""

    private var suggestions: [ItemDef] {
        guard !searchText.isEmpty else { return [] }
        return content.items.filter { !$0.untradable && $0.name.localizedCaseInsensitiveContains(searchText) }.prefix(8).map { $0 }
    }

    @ViewBuilder
    private var browse: some View {
        if let f = model.filter {
            Section {
                HStack {
                    NavigationLink(value: f) {
                        Label { Text("Price history: \(content.name(f))") } icon: { PixelIcon(key: f, size: 24) }
                    }
                    Button {
                        model.filter = nil
                        Task { await model.load() }
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel(Text("Clear filter"))
                }
            }
        }
        Section(model.filter == nil ? "Cheapest listings" : "Listings") {
            if !model.loaded && model.error == nil { LoadingRows() }
            if model.loaded && model.listings.isEmpty {
                EmptyState("Nothing for sale", systemImage: "storefront", message: "List something from your inventory.")
            }
            ForEach(model.listings, id: \.id) { e in
                Button { buying = e } label: { ListingRow(entry: e) }
                    .buttonStyle(.plain)
                    .task { if e.id == model.listings.last?.id { await model.loadMore() } }
            }
        }
    }

    @ViewBuilder
    private var mine: some View {
        Section("Active") {
            if model.mine.listings.isEmpty {
                Text("No active listings").foregroundStyle(Palette.textSecondary)
            }
            ForEach(model.mine.listings, id: \.id) { l in
                HStack(spacing: 12) {
                    PixelIcon(key: l.item, size: 32)
                    VStack(alignment: .leading) {
                        Text(verbatim: content.name(l.item))
                        Text("\(l.qtyRemaining)/\(l.qtyTotal) left · ends \(l.expiresAt, style: .relative)")
                            .font(.caption).foregroundStyle(Palette.textSecondary)
                    }
                    Spacer()
                    GoldLabel(l.unitPrice, compact: true)
                }
                .swipeActions {
                    Button("Cancel", role: .destructive) { Task { await model.cancel(l) } }
                }
                .accessibilityElement(children: .combine)
                .accessibilityAction(named: Text("Cancel listing")) { Task { await model.cancel(l) } }
            }
        }
        Section("Recent trades") {
            if model.mine.trades.isEmpty {
                Text("No trades yet").foregroundStyle(Palette.textSecondary)
            }
            ForEach(model.mine.trades, id: \.value1.id) { t in
                HStack(spacing: 12) {
                    PixelIcon(key: t.value1.item, size: 28)
                    VStack(alignment: .leading) {
                        Text(t.value2.role == "seller" ? "Sold \(t.value1.qty) \(content.name(t.value1.item))" : "Bought \(t.value1.qty) \(content.name(t.value1.item))")
                        Text(t.value1.createdAt, style: .relative).font(.caption).foregroundStyle(Palette.textSecondary)
                    }
                    Spacer()
                    VStack(alignment: .trailing) {
                        GoldLabel(t.value2.role == "seller" ? t.value1.proceeds : t.value1.total, compact: true)
                        if t.value2.role == "seller" && !t.value2.paidOut {
                            Text("Pending").font(.caption2).foregroundStyle(Palette.warning)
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
    @Environment(ContentStore.self) private var content

    var body: some View {
        HStack(spacing: 12) {
            ItemTile(key: entry.item, qty: entry.instance == nil ? entry.qtyRemaining : nil, size: 32)
            VStack(alignment: .leading) {
                Text(verbatim: content.name(entry.item)).foregroundStyle(Palette.textPrimary)
                HStack(spacing: 4) {
                    if let i = entry.instance.map(JSONValue.init) {
                        Text("Tier \(i["tier"]?.int64Value ?? 1) +\(i["upgrade_level"]?.int64Value ?? 0)")
                    }
                    Text(verbatim: entry.seller)
                }
                .font(.caption).foregroundStyle(Palette.textSecondary)
            }
            Spacer()
            GoldLabel(entry.unitPrice, compact: true)
        }
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// One item: price history chart (Swift Charts) and its listings.
struct ItemMarketScreen: View {
    let item: String
    let model: MarketModel
    @Binding var buying: BrowseEntry?
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content

    var body: some View {
        List {
            Section("Last 90 days") {
                if let days = model.history[item] {
                    if days.isEmpty {
                        Text("No trades yet").foregroundStyle(Palette.textSecondary)
                    } else {
                        PriceChart(days: days)
                    }
                } else {
                    ProgressView()
                }
            }
            Section("Listings") {
                ForEach(model.listings.filter { $0.item == item }, id: \.id) { e in
                    Button { buying = e } label: { ListingRow(entry: e) }
                        .buttonStyle(.plain)
                }
            }
            if let def = content.item(item), !def.untradable, (store.snapshot?.qty(item) ?? 0) > 0 {
                Button {
                    model.draft = ListingDraft(item: item, instance: nil)
                } label: {
                    Label("Sell yours", systemImage: "tag")
                }
            }
        }
        .navigationTitle(Text(verbatim: content.name(item)))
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
                    .foregroundStyle(Palette.accent.opacity(0.18))
                LineMark(x: .value("Day", d.day, unit: .day), y: .value("Average", Double(d.avgPrice)))
                    .foregroundStyle(Palette.accent)
                    .interpolationMethod(.monotone)
            }
            .chartYAxisLabel { Text("Gold") }
            .frame(height: 180)
            .accessibilityLabel(Text("Average price by day, with the daily low and high"))
            Chart(days, id: \.day) { d in
                BarMark(x: .value("Day", d.day, unit: .day), y: .value("Volume", Double(d.volume)))
                    .foregroundStyle(Palette.textSecondary.opacity(0.6))
            }
            .chartYAxisLabel { Text("Sold") }
            .frame(height: 80)
            .accessibilityLabel(Text("Quantity sold by day"))
        }
        .padding(.vertical, 4)
    }
}

struct BuySheet: View {
    let entry: BrowseEntry
    let model: MarketModel
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @Environment(\.dismiss) private var dismiss
    @State private var qty: Int64 = 1

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    HStack(spacing: 12) {
                        ItemTile(key: entry.item, size: 48)
                        VStack(alignment: .leading) {
                            Text(verbatim: content.name(entry.item)).font(.headline)
                            Text("Sold by \(entry.seller)").font(.caption).foregroundStyle(Palette.textSecondary)
                        }
                    }
                }
                Section {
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
                        Text("You have \(Format.number(gold)) gold").font(.caption)
                            .foregroundStyle(gold >= total ? Palette.textSecondary : Palette.danger)
                    }
                }
                if let e = model.error { ErrorBanner(e) }
                Section {
                    PrimaryButton("Buy", isLoading: model.isBusy("buy.\(entry.id)")) {
                        Task { if await model.buy(entry, qty: qty) { dismiss() } }
                    }
                    .accessibilityIdentifier("market.buy")
                }
            }
            .navigationTitle(Text("Buy"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } } }
        }
        .presentationDetents([.medium])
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
        NavigationStack {
            Form {
                let key = draft.item ?? draft.instance.flatMap { store.snapshot?.instance($0)?.key } ?? ""
                let have = draft.instance == nil ? (store.snapshot?.qty(key) ?? 0) : 1
                Section {
                    HStack(spacing: 12) {
                        ItemTile(key: key, qty: draft.instance == nil ? have : nil, size: 48)
                        Text(verbatim: content.name(key)).font(.headline)
                    }
                }
                Section {
                    if draft.instance == nil {
                        QuantityField("Quantity", value: $qty, in: 1...max(have, 1))
                            .accessibilityIdentifier("market.listQty")
                    }
                    TextField("Price per unit", value: $price, format: .number)
                        .keyboardType(.numberPad)
                        .accessibilityIdentifier("market.price")
                    if let price, price > 0 {
                        let (total, overflow) = price.multipliedReportingOverflow(by: qty)
                        if !overflow {
                            Text("You get \(Format.number(MarketModel.proceeds(total: total, feePct: content.marketFeePct))) gold after the \(content.marketFeePct)% fee")
                                .font(.caption).foregroundStyle(Palette.textSecondary)
                        }
                    }
                    Text("Listed for \(content.listingHours) hours. Items are held until they sell; cancel any time.")
                        .font(.caption).foregroundStyle(Palette.textSecondary)
                }
                if let e = model.error { ErrorBanner(e) }
                Section {
                    PrimaryButton("List", isLoading: model.isBusy("create")) {
                        guard let price else { return }
                        Task { if await model.create(draft, qty: qty, unitPrice: price) { dismiss() } }
                    }
                    .disabled((price ?? 0) <= 0 || (price ?? 0) > content.maxUnitPrice || have < 1)
                    .accessibilityIdentifier("market.list")
                }
            }
            .navigationTitle(Text("Sell on the market"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } } }
            .task { await model.loadHistory(key(of: draft)) }
            .onChange(of: model.history[key(of: draft)]) { _, days in
                if price == nil, let last = days?.last { price = last.avgPrice }
            }
        }
        .presentationDetents([.medium, .large])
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
        NavigationStack {
            List {
                if let snap = store.snapshot {
                    let items = Listable.items(snap, content: content)
                    let gear = Listable.instances(snap, content: content, now: snap.serverNow())
                    if items.isEmpty && gear.isEmpty {
                        EmptyState("Nothing to sell", systemImage: "tag", message: "Tradable items and idle equipment show up here.")
                    }
                    if !items.isEmpty {
                        Section("Items") {
                            ForEach(items, id: \.key) { item in
                                pickRow(key: item.key, detail: Format.number(item.qty)) {
                                    ListingDraft(item: item.key, instance: nil)
                                }
                                .accessibilityIdentifier("market.pick.\(item.key)")
                            }
                        }
                    }
                    if !gear.isEmpty {
                        Section("Equipment") {
                            ForEach(gear, id: \.id) { inst in
                                pickRow(key: inst.key, detail: String(localized: "Tier \(inst.tier)")) {
                                    ListingDraft(item: nil, instance: inst.id)
                                }
                            }
                        }
                    }
                }
            }
            .navigationTitle(Text("New listing"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
            }
        }
        .presentationDetents([.medium, .large])
    }

    private func pickRow(key: String, detail: String, draft: @escaping () -> ListingDraft) -> some View {
        Button {
            onPick(draft())
            dismiss()
        } label: {
            HStack(spacing: 12) {
                ItemTile(key: key, size: 32)
                Text(verbatim: content.name(key)).foregroundStyle(Palette.textPrimary)
                Spacer()
                Text(verbatim: detail).monospacedDigit().foregroundStyle(Palette.textSecondary)
            }
        }
        .accessibilityElement(children: .combine)
    }
}
