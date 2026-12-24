import APIClient
import Core
import Foundation
import GameContent
import GameState
import Observation

public typealias BrowseEntry = Components.Schemas.BrowseEntry
public typealias ListingView = Components.Schemas.ListingView
public typealias MyTrade = Components.Schemas.MyTrade
public typealias PriceDay = Components.Schemas.DayView

extension Components.Schemas.BrowseEntry: @retroactive Identifiable {}

/// The market endpoints (BACKEND §4, D40). Writes return `{ state, events, … }`.
public protocol MarketService: Sendable {
    func browse(item: String?, cursor: String?) async throws -> (entries: [BrowseEntry], next: String?)
    func history(item: String) async throws -> [PriceDay]
    func mine() async throws -> (listings: [ListingView], trades: [MyTrade])
    func create(item: String?, qty: Int64?, instance: Int64?, unitPrice: Int64) async throws -> GameResponse
    func cancel(listing: String) async throws -> GameResponse
    func buy(listing: String, qty: Int64) async throws -> GameResponse
}

/// What to list: a stack of an item, or one idle equipment instance.
public struct ListingDraft: Identifiable, Equatable, Sendable {
    public let item: String?
    public let instance: Int64?
    public var id: String { item ?? "instance.\(instance ?? 0)" }

    public init(item: String?, instance: Int64?) {
        self.item = item
        self.instance = instance
    }
}

@MainActor
@Observable
public final class MarketModel {
    public private(set) var listings: [BrowseEntry] = []
    public private(set) var loaded = false
    public private(set) var mine: (listings: [ListingView], trades: [MyTrade]) = ([], [])
    public private(set) var history: [String: [PriceDay]] = [:]
    public private(set) var busy: Set<String> = []
    public var error: String?
    public var notice: String?
    /// The item filter (`nil` = everything).
    public var filter: String?
    /// Set by other screens (inventory) to open the listing form.
    public var draft: ListingDraft?
    /// The server said the email isn't verified (D22): offer verification.
    public private(set) var needsVerifiedEmail = false

    @ObservationIgnored private var next: String?
    /// Pages in `listings`.
    @ObservationIgnored private var pages = 0
    @ObservationIgnored private let service: any MarketService
    @ObservationIgnored private let store: GameStore

    public init(service: any MarketService, store: GameStore) {
        self.service = service
        self.store = store
    }

    public var hasMore: Bool { next != nil }
    public func isBusy(_ id: String) -> Bool { busy.contains(id) }

    /// The first page. `quiet`: refreshed on the app's own account, so a failure isn't shown
    /// and an error the player is reading stays.
    public func load(quiet: Bool = false) async {
        var asked: String?
        repeat {
            asked = filter
            await guarded("load", quiet: quiet) {
                let page = try await self.service.browse(item: asked, cursor: nil)
                self.listings = page.entries
                self.next = page.next
                self.pages = 1
                self.loaded = true
            }
            // Another filter was chosen meanwhile: that is the list to show.
        } while asked != filter
    }

    /// Something was sold, bought or came back while the player was elsewhere (a socket note).
    public func changedElsewhere() async {
        await loadMine(quiet: true)
        // A list scrolled past its first page would jump: it refreshes when opened or pulled.
        if loaded, pages <= 1 { await load(quiet: true) }
    }

    public func loadMore() async {
        guard let cursor = next, !busy.contains("more") else { return }
        await guarded("more") {
            let asked = self.filter
            let page = try await self.service.browse(item: asked, cursor: cursor)
            guard asked == self.filter, cursor == self.next else { return }
            self.pages += 1
            let seen = Set(self.listings.map(\.id))
            self.listings += page.entries.filter { !seen.contains($0.id) }
            self.next = page.next
        }
    }

    public func loadMine(quiet: Bool = false) async {
        await guarded("mine", quiet: quiet) { self.mine = try await self.service.mine() }
    }

    public func loadHistory(_ item: String) async {
        await guarded("history.\(item)") { self.history[item] = try await self.service.history(item: item) }
    }

    public func buy(_ entry: BrowseEntry, qty: Int64) async -> Bool {
        await write("buy.\(entry.id)") {
            self.store.apply(try await self.service.buy(listing: entry.id, qty: qty))
            self.notice = String(localized: "Bought \(qty).")
        }
    }

    public func create(_ d: ListingDraft, qty: Int64, unitPrice: Int64) async -> Bool {
        await write("create") {
            self.store.apply(
                try await self.service.create(
                    item: d.instance == nil ? d.item : nil, qty: d.instance == nil ? qty : nil, instance: d.instance,
                    unitPrice: unitPrice))
            self.notice = String(localized: "Listed. Items are held until they sell or you cancel.")
        }
    }

    public func cancel(_ l: ListingView) async {
        _ = await write("cancel.\(l.id)") {
            self.store.apply(try await self.service.cancel(listing: l.id))
            self.notice = String(localized: "Listing cancelled; the items are back in your bags.")
        }
    }

    /// Writes apply their state themselves; then the lists refresh. A refused write still
    /// settled on the server, so the state catches up too.
    private func write(_ id: String, _ body: @escaping () async throws -> Void) async -> Bool {
        var ok = false
        await guarded(id) {
            try await body()
            ok = true
        }
        if !ok { await store.sync() }
        // Quietly: they must not hide how the write went.
        await load(quiet: true)
        await loadMine(quiet: true)
        return ok
    }

    private func guarded(_ id: String, quiet: Bool = false, _ body: @escaping () async throws -> Void) async {
        guard !busy.contains(id) else { return }
        busy.insert(id)
        defer { busy.remove(id) }
        do {
            try await body()
            guard !quiet else { return }
            error = nil
            needsVerifiedEmail = false
        } catch {
            let e = AppError(error)
            guard !quiet, let message = e.shown else { return }
            self.error = message
            needsVerifiedEmail = e.code == "email_not_verified"
            notice = nil
        }
    }

    /// Proceeds after the fee, `floor(total × fee_pct / 100)` (GAME_DESIGN §11), for the
    /// listing form. Display only: the server computes the real split.
    public static func proceeds(total: Int64, feePct: Int64) -> Int64 {
        let (product, overflow) = total.multipliedReportingOverflow(by: feePct)
        return overflow ? total - total / 100 * feePct : total - product / 100
    }

    public func reset() {
        listings = []
        next = nil
        pages = 0
        needsVerifiedEmail = false
        mine = ([], [])
        history = [:]
        loaded = false
        draft = nil
        filter = nil
        error = nil
        notice = nil
    }
}
