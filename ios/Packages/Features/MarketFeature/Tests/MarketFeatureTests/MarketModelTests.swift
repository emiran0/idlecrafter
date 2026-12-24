import Core
import Foundation
import GameContent
import GameState
import Synchronization
import Testing

import MarketFeature

private func decode<T: Decodable>(_ t: T.Type, _ json: String) -> T {
    let d = JSONDecoder()
    d.dateDecodingStrategy = .iso8601
    return try! d.decode(t, from: Data(json.utf8))
}

private func listing(_ id: String) -> BrowseEntry {
    decode(BrowseEntry.self, #"{"id":"\#(id)","seller_id":"s","seller":"sam","item":"mining.ore","qty_remaining":5,"unit_price":7,"created_at":"2027-01-01T00:00:00Z","expires_at":"2027-01-04T00:00:00Z"}"#)
}

private final class Stub: MarketService {
    let calls = Mutex<[String]>([])
    let failure: AppError?
    init(failure: AppError? = nil) { self.failure = failure }

    func browse(item: String?, cursor: String?) async throws -> (entries: [BrowseEntry], next: String?) {
        calls.withLock { $0.append("browse \(item ?? "-") \(cursor ?? "-")") }
        return cursor == nil ? ([listing("a"), listing("b")], "c") : ([listing("b"), listing("c")], nil)
    }
    func history(item: String) async throws -> [PriceDay] { [] }
    func mine() async throws -> (listings: [ListingView], trades: [MyTrade]) { ([], []) }
    func create(item: String?, qty: Int64?, instance: Int64?, unitPrice: Int64) async throws -> GameResponse {
        calls.withLock { $0.append("create \(item ?? "-") \(qty.map(String.init) ?? "-") \(instance.map(String.init) ?? "-") \(unitPrice)") }
        if let failure { throw failure }
        return StateFixture.response()
    }
    func cancel(listing: String) async throws -> GameResponse { StateFixture.response() }
    func buy(listing: String, qty: Int64) async throws -> GameResponse {
        calls.withLock { $0.append("buy \(listing) \(qty)") }
        if let failure { throw failure }
        return StateFixture.response()
    }
}

private struct FailingMarket: MarketService {
    let error: any Error
    func browse(item: String?, cursor: String?) async throws -> (entries: [BrowseEntry], next: String?) { throw error }
    func history(item: String) async throws -> [PriceDay] { throw error }
    func mine() async throws -> (listings: [ListingView], trades: [MyTrade]) { throw error }
    func create(item: String?, qty: Int64?, instance: Int64?, unitPrice: Int64) async throws -> GameResponse { throw error }
    func cancel(listing: String) async throws -> GameResponse { throw error }
    func buy(listing: String, qty: Int64) async throws -> GameResponse { throw error }
}

@MainActor
struct MarketModelTests {
    @Test func browsesAndPages() async {
        let stub = Stub()
        let model = MarketModel(service: stub, store: GameStore(service: FixedStateService()))
        model.filter = "mining.ore"
        await model.load()
        await model.loadMore()
        #expect(model.listings.map(\.id) == ["a", "b", "c"])
        #expect(stub.calls.withLock { $0 } == ["browse mining.ore -", "browse mining.ore c"])
    }

    @Test func listingsSendTheRightShape() async {
        let stub = Stub()
        let store = GameStore(service: FixedStateService())
        let model = MarketModel(service: stub, store: store)
        #expect(await model.create(ListingDraft(item: "mining.ore", instance: nil), qty: 3, unitPrice: 9))
        #expect(await model.create(ListingDraft(item: nil, instance: 3), qty: 3, unitPrice: 50))
        #expect(stub.calls.withLock { $0 }.filter { $0.hasPrefix("create") } == ["create mining.ore 3 - 9", "create - - 3 50"])
        #expect(store.snapshot != nil, "the write's state was applied")
    }

    @Test func unverifiedEmailIsFlagged() async {
        let model = MarketModel(
            service: Stub(failure: .server(code: "email_not_verified", status: 403, detail: nil)),
            store: GameStore(service: FixedStateService()))
        #expect(!(await model.buy(listing("a"), qty: 1)))
        #expect(model.needsVerifiedEmail)
        #expect(model.error == "Verify your email first.")
    }

    /// A redraw drops the request it caused; a refresh nobody asked for can fail in silence.
    @Test func droppedAndQuietRefreshesShowNoError() async {
        for quiet in [CancellationError() as any Error, URLError(.cancelled)] {
            let model = MarketModel(service: FailingMarket(error: quiet), store: GameStore(service: FixedStateService()))
            await model.load()
            await model.loadMine()
            #expect(model.error == nil)
        }
        let model = MarketModel(service: FailingMarket(error: URLError(.notConnectedToInternet)), store: GameStore(service: FixedStateService()))
        await model.changedElsewhere()
        #expect(model.error == nil)
        await model.loadMine()
        #expect(model.error != nil, "asked for: the player should know")
    }

    @Test func aSaleRefreshesTheFirstPageOnly() async {
        let stub = Stub()
        let model = MarketModel(service: stub, store: GameStore(service: FixedStateService()))
        await model.changedElsewhere()
        #expect(stub.calls.withLock { $0 }.isEmpty, "never opened")
        await model.load()
        await model.changedElsewhere()
        #expect(stub.calls.withLock { $0 }.count == 2)
        await model.loadMore()
        await model.changedElsewhere()
        #expect(stub.calls.withLock { $0 }.count == 3, "a scrolled list doesn't jump")
        #expect(model.listings.count == 3)
    }

    @Test func feeRoundsDownLikeTheServer() {
        #expect(MarketModel.proceeds(total: 99, feePct: 5) == 95, "fee floor(4.95) = 4")
        #expect(MarketModel.proceeds(total: 100, feePct: 5) == 95)
        #expect(MarketModel.proceeds(total: 10, feePct: 0) == 10)
    }
}

@MainActor
struct ListableTests {
    @Test func onlyTradableStacksAndIdleGearAreOffered() {
        let content = GameContent.ContentStore(preview: .fixture)
        let snap = PlayerSnapshot(StateFixture.state())
        let items = Listable.items(snap, content: content).map(\.key)
        #expect(items.contains("mining.stone"))
        #expect(!items.contains("quest.gem"), "quest materials never go on the market")
        // Pick running, forge busy, sword equipped: nothing idle.
        #expect(Listable.instances(snap, content: content, now: snap.serverNow()).isEmpty)
        let unequipped = PlayerSnapshot(StateFixture.state(
            StateFixture.json.replacingOccurrences(of: #""equipped":{"weapon":3}"#, with: #""equipped":{}"#)))
        #expect(Listable.instances(unequipped, content: content, now: unequipped.serverNow()).map(\.key) == ["combat.sword"])
    }
}
