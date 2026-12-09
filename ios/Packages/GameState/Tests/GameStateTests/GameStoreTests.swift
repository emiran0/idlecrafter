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

    private static let noon = ISO8601DateFormatter().date(from: "2027-01-01T12:00:00Z")!

    @Test func productionSyncsOnlyWhileWatchedAndAtMostEvery10s() {
        let store = GameStore(service: CountingService())
        let t = Self.noon
        store.apply(state: StateFixture.state(), events: [], at: t)
        // Not watching: only the forge's whole job (12:00:06) counts.
        #expect(store.resyncDelay(now: t) == 6.5)
        store.watchProduction(true)
        // Watching: the next roll (12:00:03) and unit end (12:00:02) are due, but the last
        // sync was just now, so the 10 s floor wins over them; the job still ends first.
        #expect(store.resyncDelay(now: t) == 6.5)
        // 8 s later the job has ended; production is due, 2 s left of the floor.
        #expect(store.resyncDelay(now: t.addingTimeInterval(8)) == 2)
        store.watchProduction(false)
        #expect(store.resyncDelay(now: t.addingTimeInterval(8)) == nil)
        store.watchProduction(true)
        store.setActive(false)
        #expect(store.resyncDelay(now: t) == nil, "no timers in the background")
        store.setActive(true)
        #expect(store.resyncDelay(now: t) == 6.5)
    }

    @Test func echoesOfOurOwnEventsAreNotFetchedAgain() async {
        let service = CountingService()
        let store = GameStore(service: service)
        let event = #"{"type":"item_produced","instance":1,"item":"mining.stone","qty":1}"#
        store.apply(StateFixture.response(events: "[\(event)]"))
        let echo = try! JSONDecoder().decode(JSONValue.self, from: Data(#"{"events":[\#(event)]}"#.utf8))
        await store.handlePlayerEvent(seq: 1, data: echo)
        #expect(service.calls.withLock { $0 } == 0, "the state for these events is already here")
        // The same events again (another device, or a second settle) are news.
        await store.handlePlayerEvent(seq: 2, data: echo)
        #expect(service.calls.withLock { $0 } == 1)
    }

    @Test func oldBatchesNeverSwallowANewPush() async {
        let service = CountingService()
        let store = GameStore(service: service)
        let event = #"{"type":"item_produced","instance":1,"item":"mining.stone","qty":1}"#
        // Applied long ago (its echo was lost or came first): a matching push now is news.
        store.apply(StateFixture.response(events: "[\(event)]"), at: Date().addingTimeInterval(-60))
        let push = try! JSONDecoder().decode(JSONValue.self, from: Data(#"{"events":[\#(event)]}"#.utf8))
        await store.handlePlayerEvent(seq: 7, data: push)
        #expect(service.calls.withLock { $0 } == 1)
    }

    @Test func fullProducersDontDriveSyncs() {
        // The forge's job finished: only the pick's roll (12:00:03) is left.
        let json = StateFixture.json.replacingOccurrences(of: #""count":3,"done":1"#, with: #""count":1,"done":1"#)
        let snap = PlayerSnapshot(StateFixture.state(json))
        #expect(snap.nextProductionChange() == ISO8601DateFormatter().date(from: "2027-01-01T12:00:03Z"))
        #expect(snap.nextProductionChange(skipping: { _ in true }) == nil, "a full producer can't change anything")

        let store = GameStore(service: CountingService())
        store.setProducerIsFull { _, _ in true }
        store.apply(state: StateFixture.state(json), events: [], at: Self.noon)
        store.watchProduction(true)
        #expect(store.resyncDelay(now: Self.noon.addingTimeInterval(8)) == nil)
    }

    @Test func headJobProjectsFinishedUnits() throws {
        let snap = PlayerSnapshot(StateFixture.state())
        let job = try #require(snap.instance(2)?.queue.first)
        let f = ISO8601DateFormatter()
        // 11:59:58 + 4 s per unit, 2 units left.
        let p = job.projected(at: f.date(from: "2027-01-01T12:00:03Z")!)
        #expect(p.done == 2)
        #expect(p.unitStart == f.date(from: "2027-01-01T12:00:02Z"))
        #expect(p.unitEnd == f.date(from: "2027-01-01T12:00:06Z"))
        let end = job.projected(at: f.date(from: "2027-01-01T12:01:00Z")!)
        #expect(end.done == 3, "never past the job's count")
        #expect(job.projected(at: f.date(from: "2027-01-01T11:00:00Z")!).done == 1, "before the start")
    }

    @Test func levelProgressComesFromTheServer() {
        let snap = PlayerSnapshot(StateFixture.state())
        #expect(snap.levelProgress("mining") == 0.25, "150 XP between 100 and 300")
        #expect(snap.nextLevelXP("mining") == 300)
        #expect(snap.levelProgress("combat") == 1, "max level")
        #expect(snap.nextLevelXP("combat") == nil)
    }

    @Test func itemGroupsCanBeScopedToOneSkill() {
        let content = ContentStore(preview: .fixture)
        let snap = PlayerSnapshot(StateFixture.state())
        let all = ItemGroups.groups(snap, content: content)
        let mining = ItemGroups.groups(snap, content: content, category: "mining")
        #expect(mining.count == 1)
        #expect(mining.first?.items == all.first { $0.category == "mining" }?.items)
        #expect(ItemGroups.groups(snap, content: content, category: "nothing").isEmpty)
    }

    @Test func deadlinesSkipProducerTicks() {
        let snap = PlayerSnapshot(StateFixture.state())
        // The forge's head job: started 11:59:58, 2 units left × 4 s.
        #expect(snap.nextDeadline == ISO8601DateFormatter().date(from: "2027-01-01T12:00:06Z"))
        // Production: the forge's unit (12:00:02) before the pick's roll (12:00:03).
        #expect(snap.nextProductionChange() == ISO8601DateFormatter().date(from: "2027-01-01T12:00:02Z"))
    }
}
