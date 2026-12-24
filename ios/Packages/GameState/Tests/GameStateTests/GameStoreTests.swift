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

private struct FailingService: StateService {
    func state() async throws -> GameResponse { throw URLError(.notConnectedToInternet) }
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

    @Test func productionSyncsOnlyWhileWatchedAndAtMostEvery5s() {
        let store = GameStore(service: CountingService())
        let t = Self.noon
        store.apply(state: StateFixture.state(), events: [], at: t)
        // Not watching: only the forge's whole job (12:00:06) counts.
        #expect(store.resyncDelay(now: t) == 6.5)
        store.watchProduction(true)
        // Watching: the unit end (12:00:02) and next roll (12:00:03) are due sooner than the
        // floor allows, so it wins.
        #expect(store.resyncDelay(now: t) == 4.75)
        // 4 s later: what is left of the floor.
        #expect(store.resyncDelay(now: t.addingTimeInterval(4)) == 0.75)
        store.watchProduction(false)
        #expect(store.resyncDelay(now: t.addingTimeInterval(4)) == 2.5)
        store.watchProduction(true)
        store.setActive(false)
        #expect(store.resyncDelay(now: t) == nil, "no timers in the background")
        store.setActive(true)
        #expect(store.resyncDelay(now: t) == 4.75)
    }

    @Test func aSlowRequestDoesNotPushTheNextOnePastARoll() {
        let store = GameStore(service: CountingService())
        store.watchProduction(true)
        // Asked at 12:00:00, answered 2 s later: the floor counts from the question.
        store.apply(state: Self.state(at: 2, producers: [5]), events: [], at: Self.noon.addingTimeInterval(2), requestedAt: Self.noon)
        #expect(store.resyncDelay(now: Self.noon.addingTimeInterval(2)) == 3.5, "half a second after the roll at 12:00:05")
    }

    /// A state at `second` past noon: a producer per phase, rolling every 5 s, and a station job
    /// per future end.
    private static func state(at second: Double, producers phases: [Double], jobEnds: [Double] = []) -> StateView {
        var state = StateFixture.state()
        state.serverTime = noon.addingTimeInterval(second)
        state.settledAt = state.serverTime
        let producer = state.instances[0]
        var station = state.instances[1]
        state.instances = phases.map { phase in
            var i = producer
            i.nextTickAt = noon.addingTimeInterval(phase + ((second - phase) / 5).rounded(.down) * 5 + 5)
            return i
        }
        for end in jobEnds where end > second {
            var job = station.queue[0]
            job.count = 1
            job.done = 0
            job.unitSeconds = 60
            job.unitStartedAt = noon.addingTimeInterval(end - 60)
            station.queue = [job]
            state.instances.append(station)
        }
        return state
    }

    /// Requests the timer makes in a minute, each answered after `latency`.
    private func requestsInAMinute(producers: [Double], jobEnds: [Double] = [], latency: Double = 0.2) -> [Double] {
        let store = GameStore(service: CountingService())
        store.watchProduction(true)
        var asked: [Double] = []
        var t = 0.0
        while true {
            let arrived = t + latency
            store.apply(
                state: Self.state(at: arrived, producers: producers, jobEnds: jobEnds), events: [],
                at: Self.noon.addingTimeInterval(arrived), requestedAt: Self.noon.addingTimeInterval(t))
            guard let wait = store.resyncDelay(now: Self.noon.addingTimeInterval(arrived)) else { return asked }
            t = arrived + wait
            if t > 60 { return asked }
            asked.append(t)
        }
    }

    @Test func manyProducersShareOneTimer() {
        // One producer: half a second after each of its rolls, none skipped.
        let single = requestsInAMinute(producers: [0])
        #expect(single.map { ($0 * 100).rounded() / 100 } == stride(from: 5.5, to: 60, by: 5).map { $0 })
        let phases = [0, 0.7, 1.9, 2.4, 3.3, 4.6]
        #expect(requestsInAMinute(producers: phases).count <= 13)
        #expect(requestsInAMinute(producers: (0..<60).map { Double($0) / 12 }).count <= 13)
        #expect(requestsInAMinute(producers: phases, latency: 3).count <= 13, "slow network")

        // Crafts ending at their own moments: fetched right away, still far below one each.
        let ends = [3.1, 7.4, 7.9, 21, 33.3, 48.2]
        let mixed = requestsInAMinute(producers: phases, jobEnds: ends)
        #expect(mixed.count <= 13 + ends.count)
        for end in ends {
            // Answered after 0.2 s: a craft that ends meanwhile is already in the answer.
            #expect(mixed.contains { $0 + 0.2 >= end && $0 <= end + GameStore.syncGap + 0.5 }, "\(end) shows up at once")
        }
        // Something ending every half second: the firm limit holds.
        let storm = requestsInAMinute(producers: phases, jobEnds: (1..<120).map { Double($0) / 2 })
        #expect(storm.count <= 30)
        #expect(zip(storm, storm.dropFirst()).allSatisfy { $1 - $0 >= GameStore.syncGap - 0.001 })
    }

    @Test func anEndedTimerIsRetriedOnAnyScreen() async {
        let store = GameStore(service: FailingService())
        // A state from a minute ago: its craft has ended since. No production on screen.
        let at = Date().addingTimeInterval(-60)
        var state = Self.state(at: 0, producers: [], jobEnds: [10])
        state.serverTime = at
        state.instances[0].queue[0].unitStartedAt = at.addingTimeInterval(-50)
        store.apply(state: state, events: [], at: at)
        #expect(store.resyncDelay() == 0.5, "overdue: ask now")
        await store.sync()
        let wait = store.resyncDelay() ?? 0
        #expect(wait > GameStore.retryDelay - 1 && wait <= GameStore.retryDelay, "failed: try again later")
    }

    @Test func aSuccessfulActionEndsTheRetryWait() async {
        let store = GameStore(service: FailingService())
        store.watchProduction(true)
        await store.sync()
        #expect((store.resyncDelay() ?? 0) > GameStore.retryDelay - 1)
        var state = StateFixture.state()
        state.serverTime = Date()
        state.instances = [state.instances[0]]
        state.instances[0].nextTickAt = Date().addingTimeInterval(3)
        store.apply(state: state, events: [])
        #expect((store.resyncDelay() ?? 99) <= GameStore.productionFloor)
    }

    @Test func aFailedFirstSyncIsRetriedWhileWatched() async {
        let store = GameStore(service: FailingService())
        await store.sync()
        #expect(store.resyncDelay() == nil)
        store.watchProduction(true)
        #expect((store.resyncDelay() ?? 0) > GameStore.retryDelay - 1)
        store.reset()
        #expect(store.resyncDelay() == nil, "signed out")
    }

    @Test func whatEachProducerMadeIsKeptApart() {
        let store = GameStore(service: FixedStateService())
        store.apply(StateFixture.response(events: #"""
            [{"type":"item_produced","instance":1,"item":"mining.stone","qty":2},
             {"type":"item_produced","instance":5,"item":"mining.stone","qty":3},
             {"type":"item_produced","instance":5,"item":"mining.ore","qty":9}]
            """#))
        #expect(store.production.id == 1)
        #expect(store.production.gained(by: [1]).map(\.qty) == [2])
        let both = store.production.gained(by: [1, 5])
        #expect(both.map(\.key) == ["mining.ore", "mining.stone"], "the most first")
        #expect(both.map(\.qty) == [9, 5])
        #expect(store.production.gained(by: [7]).isEmpty)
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

    @Test func askingTooOftenIsNotFollowedByMoreRequests() async {
        let service = CountingService()
        let store = GameStore(service: service)
        _ = await store.perform { throw AppError.server(code: "rate_limited", status: 429, detail: nil) }
        try? await Task.sleep(for: .milliseconds(50))
        #expect(service.calls.withLock { $0 } == 0)
        _ = await store.perform { throw AppError.server(code: "not_enough_energy", status: 409, detail: nil) }
        try? await Task.sleep(for: .milliseconds(50))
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
        store.setProducerIsStuck { _, _ in true }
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

    @Test func queuedJobsAddUp() throws {
        let snap = PlayerSnapshot(StateFixture.state())
        var forge = try #require(snap.instance(2))
        let f = ISO8601DateFormatter()
        // One job: 11:59:58 + 2 units left × 4 s.
        #expect(forge.queueEndsAt == f.date(from: "2027-01-01T12:00:06Z"))
        // Two more wait: 100 × 10 s and 5 × 60 s. Their own start times mean nothing yet.
        var second = forge.queue[0]
        (second.id, second.count, second.done, second.unitSeconds, second.unitStartedAt) = (10, 100, 0, 10, .distantPast)
        var third = second
        (third.id, third.count, third.unitSeconds) = (11, 5, 60)
        forge.queue += [second, third]
        #expect(second.timeLeft == 1000)
        #expect(forge.queueEndsAt == f.date(from: "2027-01-01T12:21:46Z"))
        // The head's units finishing doesn't move the end.
        forge.queue[0].done = 2
        forge.queue[0].unitStartedAt = try #require(f.date(from: "2027-01-01T12:00:02Z"))
        #expect(forge.queueEndsAt == f.date(from: "2027-01-01T12:21:46Z"))
        forge.queue = []
        #expect(forge.queueEndsAt == nil)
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
