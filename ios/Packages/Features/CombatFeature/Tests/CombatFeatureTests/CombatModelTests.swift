import Core
import Foundation
import GameState
import Testing

import CombatFeature

private let biomesJSON = #"""
{"energy":40,"biomes":[{"key":"forest","unlocked":true,"monsters":["forest.slime"],
 "difficulties":[{"key":"normal","unlocked":true,"energy_cost":5,"stat_mult":1,"loot_mult":1,"xp_mult":1},
                 {"key":"hard","unlocked":false,"energy_cost":8,"stat_mult":1.6,"loot_mult":1.5,"xp_mult":1.8}]}]}
"""#

private struct StubCombat: CombatService {
    func biomes() async throws -> BiomesView {
        try JSONDecoder().decode(BiomesView.self, from: Data(biomesJSON.utf8))
    }
}

private let battle = #"""
{"id":"00000000-0000-0000-0000-000000000001","created_at":"2027-01-01T12:00:00Z",
 "biome":"forest","difficulty":"normal","monster":"forest.slime","seed":1,"energy_spent":5,"gold":3,
 "items":{"mining.ore":1},"xp":8,
 "log":{"won":true,"turns":2,"player_hp":45,"monster_hp":0,"player_max_hp":55,"monster_max_hp":20,
        "entries":[{"turn":1,"actor":"player","target":"monster","action":"attack","value":11,"hp":9},
                   {"turn":1,"actor":"monster","target":"player","action":"attack","value":10,"hp":45},
                   {"turn":2,"actor":"player","target":"monster","action":"crit","value":16,"hp":0}]}}
"""#

@MainActor
struct CombatModelTests {
    @Test func reportDecodesAndReplaysHP() throws {
        let report = try #require(BattleReport(try JSONDecoder().decode(JSONValue.self, from: Data(battle.utf8))))
        #expect(report.won)
        #expect(report.entries.count == 3)
        #expect(report.hp(after: 0) == (55, 20))
        #expect(report.hp(after: 2) == (45, 9))
        #expect(report.hp(after: 3) == (45, 0))
        #expect(report.items == ["mining.ore": 1])
        #expect(report.id == "00000000-0000-0000-0000-000000000001", "the replay is keyed by the battle id")
    }

    @Test func oldReportsGuessMaxHP() throws {
        let old = battle.replacingOccurrences(of: #""player_max_hp":55,"monster_max_hp":20,"#, with: "")
        let report = try #require(BattleReport(try JSONDecoder().decode(JSONValue.self, from: Data(old.utf8))))
        #expect(report.playerMaxHP == 45)
        #expect(report.monsterMaxHP == 9)
    }

    /// Reloading the list after every fight is what ran players into the request limit.
    @Test func aFightAloneDoesntReloadTheBiomes() {
        var state = StateFixture.state()
        let before = CombatModel.Conditions(PlayerSnapshot(state))
        state.energy -= 5
        state.gold += 3
        #expect(CombatModel.Conditions(PlayerSnapshot(state)) == before)
        state.quests.claimed.append("main.new")
        #expect(CombatModel.Conditions(PlayerSnapshot(state)) != before)
        #expect(CombatModel.Conditions(nil) == nil)
    }

    @Test func fightCostComesFromTheList() async {
        let model = CombatModel(service: StubCombat(), runner: ActionRunner(store: GameStore(service: FixedStateService()), actions: RecordingActions()))
        #expect(model.energyCost(biome: "forest", difficulty: "hard") == nil)
        await model.load()
        #expect(model.energyCost(biome: "forest", difficulty: "hard") == 8)
    }

    @Test func aRefusedFightStaysOutOfTheLoadout() async {
        let tired = RecordingActions(failure: .server(code: "not_enough_energy", status: 409, detail: nil))
        let model = CombatModel(service: StubCombat(), runner: ActionRunner(store: GameStore(service: FixedStateService()), actions: tired))
        _ = await model.fight(biome: "forest", difficulty: "normal")
        #expect(model.runner.error != nil)
        #expect(model.gear.error == nil)
    }

    @Test func fightUsesTheRunnerAndReloadsBiomes() async {
        let actions = RecordingActions(response: StateFixture.response())
        let model = CombatModel(service: StubCombat(), runner: ActionRunner(store: GameStore(service: FixedStateService()), actions: actions))
        await model.load()
        let forest = model.biomes?.biomes.first
        #expect(forest.flatMap(model.selectedDifficulty)?.key == "normal")
        model.difficulty["forest"] = "hard"
        #expect(forest.flatMap(model.selectedDifficulty)?.key == "normal", "a locked choice falls back")
        _ = await model.fight(biome: "forest", difficulty: "normal")
        #expect(actions.recorded == ["fight forest normal"])
        #expect(model.lastBattle == nil, "the fixture response has no battle")
    }
}
