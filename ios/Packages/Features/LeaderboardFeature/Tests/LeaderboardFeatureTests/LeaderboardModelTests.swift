import Foundation
import Synchronization
import Testing

import LeaderboardFeature

private func entry(_ rank: Int, _ id: Int) -> LeaderboardEntry {
    let json = #"{"rank":\#(rank),"user_id":"00000000-0000-0000-0000-00000000000\#(id)","username":"p\#(id)","total_level":\#(20 - rank),"total_xp":100}"#
    return try! JSONDecoder().decode(LeaderboardEntry.self, from: Data(json.utf8))
}

private final class Stub: LeaderboardService {
    let cursors = Mutex<[String?]>([])
    let meCalls = Mutex(0)
    func page(cursor: String?) async throws -> (entries: [LeaderboardEntry], next: String?) {
        cursors.withLock { $0.append(cursor) }
        return cursor == nil ? ([entry(1, 1), entry(2, 2)], "c2") : ([entry(2, 2), entry(3, 3)], nil)
    }
    func me() async throws -> MyRank {
        meCalls.withLock { $0 += 1 }
        return try JSONDecoder().decode(MyRank.self, from: Data(#"{"rank":2,"total_level":18,"total_xp":100,"players":3}"#.utf8))
    }
}

@MainActor
struct LeaderboardModelTests {
    @Test func pagesWithoutRepeats() async {
        let stub = Stub()
        let model = LeaderboardModel(service: stub)
        await model.refresh()
        #expect(model.me?.rank == 2)
        #expect(model.hasMore)
        await model.loadMore()
        #expect(model.entries.map(\.username) == ["p1", "p2", "p3"])
        #expect(!model.hasMore)
        await model.loadMore()
        #expect(stub.cursors.withLock { $0 } == [nil, "c2"])
    }

    @Test func staleOnlyAfterTheCacheWindow() async {
        let stub = Stub()
        let model = LeaderboardModel(service: stub)
        await model.refreshIfStale()
        await model.refreshIfStale()
        #expect(stub.cursors.withLock { $0 } == [nil], "fresh: no second load")
        await model.refreshIfStale(now: Date().addingTimeInterval(LeaderboardModel.maxAge + 1))
        #expect(stub.cursors.withLock { $0 } == [nil, nil])
    }

    @Test func rankChangesNeverResetAScrolledBoard() async {
        let stub = Stub()
        let model = LeaderboardModel(service: stub)
        await model.refresh()
        await model.loadMore()
        model.setVisible(true)
        let later = Date().addingTimeInterval(LeaderboardModel.maxAge + 1)
        await model.rankChanged(now: later)
        #expect(model.entries.map(\.username) == ["p1", "p2", "p3"], "the loaded pages stay")
        #expect(stub.meCalls.withLock { $0 } == 2, "only my rank was refreshed")
        model.setVisible(false)
        await model.rankChanged(now: later.addingTimeInterval(100))
        #expect(stub.meCalls.withLock { $0 } == 2, "hidden: nothing")
    }
}
