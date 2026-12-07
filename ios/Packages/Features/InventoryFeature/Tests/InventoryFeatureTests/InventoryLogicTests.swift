import Core
import GameContent
import GameState
import Testing

import InventoryFeature

@MainActor
struct InventoryLogicTests {
    let content = ContentStore(preview: .fixture)

    @Test func groupsFollowCategoryOrder() {
        let groups = InventoryLogic.groups(PlayerSnapshot(StateFixture.state()), content: content)
        #expect(groups.map(\.category) == ["mining", "cooking"])
        #expect(groups[0].items.map(\.key) == ["quest.gem", "mining.ore", "mining.stone"], "by name: Gem, Ore, Stone")
        #expect(groups[1].items.first?.qty == 3)
    }

    @Test func previews() throws {
        let ore = try #require(content.item("mining.ore"))
        #expect(InventoryLogic.saleEstimate(ore, qty: 3, multiplier: 1) == 12)
        #expect(InventoryLogic.saleEstimate(ore, qty: 3, multiplier: 0.5) == 6)

        let p = InventoryLogic.eatPreview(energyPer: 10, qty: 3, energy: 85, max: 100)
        #expect(p.gain == 15)
        #expect(p.wasted == 15)
    }

    @Test func wastedEnergyFromEvents() {
        let events = [
            GameEvent(type: "item_used", fields: .object([:])),
            GameEvent(type: "energy_changed", fields: .object(["from": .number(95), "to": .number(100), "wasted": .number(5)])),
        ]
        #expect(InventoryLogic.wasted(in: events) == 5)
    }

    @Test func sellAndUseGoThroughTheRunner() async {
        let actions = RecordingActions()
        let runner = ActionRunner(store: GameStore(service: FixedStateService()), actions: actions)
        await runner.run("sell") { try await $0.sell(item: "mining.stone", qty: 10) }
        await runner.run("use") { try await $0.use(item: "cooking.stew", qty: 2) }
        #expect(actions.recorded == ["sell mining.stone 10", "use cooking.stew 2"])
    }
}
