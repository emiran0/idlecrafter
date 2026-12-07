import Testing

import GameContent

@MainActor
struct TypedTests {
    let store = ContentStore(preview: .fixture)

    @Test func levelCurves() throws {
        let table = try #require(store.category("mining"))
        #expect(table.maxLevel == 3)
        #expect(table.nextThreshold(level: 1) == 100)
        #expect(table.progress(level: 1, xp: 50) == 0.5)
        #expect(table.progress(level: 2, xp: 200) == 0.5)
        #expect(table.progress(level: 3, xp: 999) == 1)
        #expect(table.nextThreshold(level: 3) == nil)

        // Geometric: level 2 needs 50, then ×2 (domain::progression::level_for).
        let geo = try #require(store.category("cooking"))
        #expect(geo.thresholds == [0, 50, 100, 200])
        #expect(geo.maxLevel == 4)
    }

    @Test func entriesDecode() throws {
        #expect(store.items.count == 5)
        #expect(store.item("quest.gem")?.untradable == true)

        let pick = try #require(store.equipment("mining.pick"))
        #expect(pick.kind == .tool)
        #expect(pick.tier(2)?.levelReq == 2)
        #expect(pick.tier(1)?.craft?.inputs["mining.stone"] == 10)
        #expect(store.equipment("mining.forge")?.tier(1)?.queueSlots == 2)
        #expect(store.equipment("combat.sword")?.slot == "weapon")

        // Producers and consumables have no `key`, but still load.
        let producer = try #require(store.producer(equipment: "mining.pick", tier: 1))
        #expect(producer.outputs.map(\.item) == ["mining.stone", "mining.ore"])
        #expect(producer.storageCap == 500)
        #expect(store.consumable("cooking.stew")?.energy == 10)

        let recipe = try #require(store.recipe("cooking.stew"))
        #expect(recipe.levelReq == ["cooking": 2])
        #expect(recipe.name == "Stew")
        #expect(recipe.minStationTier == 1)

        let forest = try #require(store.biome("forest"))
        #expect(forest.difficulties.map(\.key) == ["normal", "hard"])
        #expect(forest.difficulties[1].unlock.levels == ["combat": 2])

        #expect(store.questGroups.map(\.key) == ["tutorial", "guide"])
        let q = try #require(store.quest("q.one"))
        #expect(q.name == "First Pick")
        #expect(q.objectives.first?.subject == "mining.pick")
        #expect(q.rewardXP["mining"] == 50)
        #expect(store.equipmentSlots == ["weapon", "chest"])
        #expect(store.combatCategory == "combat")
    }

    @Test func sharedKeysPreferTheNamedEntry() {
        // `forest.slime` is a monster and a loot table; `loot_table` sorts first.
        #expect(store.name("forest.slime") == "Slime")
        #expect(store.entry("forest.slime")?.kind == "monster")
    }

    @Test func iconsResolveThroughTheEntry() {
        #expect(store.iconKey("mining") == "category.mining")
        #expect(store.iconKey("mining.stone") == "mining.stone")
        #expect(store.resolvedIconURL("mining.stone")?.lastPathComponent == "aaa.png")
    }
}
