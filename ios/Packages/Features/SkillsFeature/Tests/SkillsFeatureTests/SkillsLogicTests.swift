import Foundation
import GameContent
import GameState
import Testing

import SkillsFeature

@MainActor
struct SkillsLogicTests {
    let content = ContentStore(preview: .fixture)
    let snap = PlayerSnapshot(StateFixture.state())

    @Test func craftOptions() throws {
        // The pick: one owned (max 1), so only its tier-up, which needs bars the player lacks.
        let pick = try #require(content.equipment("mining.pick"))
        let options = SkillsLogic.craftOptions(pick, snapshot: snap)
        #expect(options.map(\.tier) == [2])
        #expect(options[0].instance == 1)
        #expect(options[0].blockers == [.missingInputs])

        // The forge is owned once (max 1 by default) and has no tier 2: nothing to craft.
        let forge = try #require(content.equipment("mining.forge"))
        #expect(SkillsLogic.craftOptions(forge, snapshot: snap).isEmpty)
        #expect(SkillsLogic.craftable(category: "mining", snapshot: snap, content: content).map(\.key) == ["mining.pick"])
    }

    @Test func recipes() throws {
        let bar = try #require(content.recipe("mining.bar"))
        #expect(SkillsLogic.recipeBlockers(bar, stationTier: 1, snapshot: snap).isEmpty)
        #expect(SkillsLogic.maxCount(bar, snapshot: snap) == 3, "7 ore / 2 per bar")

        let stew = try #require(content.recipe("cooking.stew"))
        #expect(SkillsLogic.recipeBlockers(stew, stationTier: 1, snapshot: snap) == [.level(category: "cooking", needed: 2)])
        #expect(SkillsLogic.recipeBlockers(bar, stationTier: 0, snapshot: snap) == [.stationTier(needed: 1)])
    }

    @Test func stationsByCategory() {
        #expect(SkillsLogic.stations(category: "mining", snapshot: snap, content: content).map(\.id) == [2])
    }

    /// A piece being crafted keeps its row although no more can be crafted; done, it is gear.
    @Test func whatIsBeingCraftedKeepsItsRow() throws {
        #expect(SkillsLogic.gear(category: "combat", snapshot: snap, content: content).map(\.id) == [3])
        #expect(SkillsLogic.gear(category: "mining", snapshot: snap, content: content).isEmpty)
        var state = StateFixture.state()
        var second = state.instances[2]
        second.id = 9
        second.readyAt = state.serverTime.addingTimeInterval(60)
        state.instances.append(second)
        let busy = PlayerSnapshot(state)
        let def = try #require(content.equipment(second.key))
        #expect(SkillsLogic.gear(category: "combat", snapshot: busy, content: content).map(\.id) == [3])
        #expect(SkillsLogic.inProgress(def, snapshot: busy).map(\.id) == [9])
        #expect(SkillsLogic.craftable(category: "combat", snapshot: busy, content: content).map(\.key).contains(second.key))
        #expect(!SkillsLogic.craftOptions(def, snapshot: busy).contains { $0.instance == 9 }, "not while it is on the anvil")
    }

    @Test func runnerAppliesAndReportsErrors() async {
        let store = GameStore(service: FixedStateService())
        let ok = RecordingActions()
        let runner = ActionRunner(store: store, actions: ok)
        await runner.run("x") { try await $0.setEnabled(instance: 1, enabled: true) }
        #expect(ok.recorded == ["enable 1 true"])
        #expect(store.snapshot != nil)
        #expect(runner.error == nil)

        let failing = ActionRunner(store: store, actions: RecordingActions(failure: .server(code: "queue_full", status: 409, detail: nil)))
        await failing.run("y") { try await $0.queueJob(station: 2, recipe: "mining.bar", count: 1) }
        #expect(failing.error == "This station's queue is full.")
    }
}
