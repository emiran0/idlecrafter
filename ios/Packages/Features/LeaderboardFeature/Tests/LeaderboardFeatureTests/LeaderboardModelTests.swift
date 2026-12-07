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
    func page(cursor: String?) async throws -> (entries: [LeaderboardEntry], next: String?) {
        cursors.withLock { $0.append(cursor) }
        return cursor == nil ? ([entry(1, 1), entry(2, 2)], "c2") : ([entry(2, 2), entry(3, 3)], nil)
    }
    func me() async throws -> MyRank {
        try JSONDecoder().decode(MyRank.self, from: Data(#"{"rank":2,"total_level":18,"total_xp":100,"players":3}"#.utf8))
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
}
