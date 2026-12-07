import Core
import Foundation
import GameContent
import Synchronization
import Testing

import GameState

private final class CountingService: StateService {
    let calls = Mutex(0)
    let response: GameResponse
    init(_ r: GameResponse = StateFixture.response()) { response = r }
    func state() async throws -> GameResponse {
        calls.withLock { $0 += 1 }
        try await Task.sleep(for: .milliseconds(20))
        return response
    }
}

private func later(_ settled: String) -> String {
    StateFixture.json.replacingOccurrences(
        of: #""settled_at":"2027-01-01T12:00:00Z""#, with: #""settled_at":"\#(settled)""#)
}

@MainActor
struct GameStoreTests {
    @Test func syncAppliesAndSharesOneRequest() async {
        let service = CountingService()
        let store = GameStore(service: service)
        async let a: Void = store.sync()
        async let b: Void = store.sync()
        _ = await (a, b)
        #expect(service.calls.withLock { $0 } == 1)
        #expect(store.snapshot?.gold == 120)
        #expect(store.snapshot?.qty("mining.stone") == 42)
        #expect(store.snapshot?.level("mining") == 2)
        #expect(store.snapshot?.slot(of: 3) == "weapon")
        #expect(store.snapshot?.combatStats["attack"] == 11.4)
        #expect(store.snapshot?.instance(3)?.nextUpgrade?.gold == 80)
    }

    @Test func olderStateNeverRollsBack() {
        let store = GameStore(service: FixedStateService())
        store.apply(StateFixture.response(later("2027-01-01T12:05:00Z")))
        store.apply(StateFixture.response())
        #expect(store.snapshot?.raw.settledAt == ISO8601DateFormatter().date(from: "2027-01-01T12:05:00Z"))
    }

    @Test func eventsBecomeLinesAndReachListeners() {
        let store = GameStore(service: FixedStateService())
        store.setNamer { $0 == "mining.stone" ? "Stone" : $0 }
        var heard: [String] = []
        store.onEvents { heard += $0.map(\.type) }
        store.apply(StateFixture.response(events: #"""
            [{"type":"item_produced","instance":1,"item":"mining.stone","qty":2},
             {"type":"item_produced","instance":1,"item":"mining.stone","qty":3},
             {"type":"stat_changed","stat":"x","value":1},
             {"type":"level_up","category":"mining","level":2}]
            """#))
        #expect(heard == ["item_produced", "item_produced", "stat_changed", "level_up"])
        #expect(store.recent.map(\.text) == ["Produced 5 Stone", "mining reached level 2!"])
    }

    @Test func socketDuplicatesAreDropped() async {
        let service = CountingService()
        let store = GameStore(service: service)
        let note: JSONValue = .object(["user_id": .string("u"), "friend_event": .string("accepted")])
        await store.handlePlayerEvent(seq: 7, data: note)
        await store.handlePlayerEvent(seq: 7, data: note)
        #expect(service.calls.withLock { $0 } == 1)
        #expect(store.recent.count == 1)

        store.reset()
        #expect(store.snapshot == nil)
        #expect(store.recent.isEmpty)
    }

    @Test func aSyncFinishingAfterSignOutIsDropped() async {
        let store = GameStore(service: CountingService())
        let running = Task { await store.sync() }
        try? await Task.sleep(for: .milliseconds(5))
        store.reset()
        await running.value
        #expect(store.snapshot == nil, "the previous player's state must not come back")
    }

    @Test func tutorialFollowsTheFirstGroup() {
        let content = ContentStore(preview: .fixture)
        let snap = PlayerSnapshot(StateFixture.state())
        let step = TutorialGuide.step(snapshot: snap, content: content)
        #expect(step?.quest == "q.two")
        #expect(step?.kind == "produce_items")
        #expect(step?.subject == "mining.stone")

        let ready = StateFixture.state(StateFixture.json.replacingOccurrences(of: #""ready":false"#, with: #""ready":true"#))
        #expect(TutorialGuide.step(snapshot: PlayerSnapshot(ready), content: content)?.kind == TutorialStep.claim)

        let done = StateFixture.state(StateFixture.json.replacingOccurrences(of: #""key":"q.two""#, with: #""key":"q.three""#))
        #expect(TutorialGuide.step(snapshot: PlayerSnapshot(done), content: content) == nil, "guide quests aren't the tutorial")
    }

    @Test func deadlinesSkipProducerTicks() {
        let snap = PlayerSnapshot(StateFixture.state())
        // The forge's head job: started 11:59:58, 2 units left × 4 s.
        #expect(snap.nextDeadline == ISO8601DateFormatter().date(from: "2027-01-01T12:00:06Z"))
    }
}
