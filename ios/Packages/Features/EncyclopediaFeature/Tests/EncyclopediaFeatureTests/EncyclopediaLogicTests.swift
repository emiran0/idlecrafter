import GameContent
import Testing

import EncyclopediaFeature

@MainActor
struct EncyclopediaLogicTests {
    let content = ContentStore(preview: .fixture)

    @Test func whereThingsComeFrom() {
        let ore = EncyclopediaLogic.sources(of: "mining.ore", content: content)
        #expect(ore.map(\.key) == ["mining.pick", "forest.slime"])
        #expect(ore.first?.kind == .producer(tier: 1, chance: 0.25))
        #expect(EncyclopediaLogic.sources(of: "mining.bar", content: content).map(\.kind) == [.recipe(station: "mining.forge")])
    }

    @Test func whatThingsAreFor() {
        #expect(EncyclopediaLogic.uses(of: "mining.ore", content: content) == ["mining.bar", "cooking.stew"])
        #expect(EncyclopediaLogic.uses(of: "mining.bar", content: content) == ["mining.pick", "combat.sword"])
        #expect(EncyclopediaLogic.uses(of: "mining.stone", content: content) == ["mining.pick", "mining.forge"])
    }

    @Test func monstersAndBiomes() {
        #expect(EncyclopediaLogic.biomes(of: "forest.slime", content: content) == ["forest"])
        #expect(EncyclopediaLogic.monsters(in: "forest", content: content) == ["forest.slime"])
    }
}
