import GameContent
import GameState
import Testing

import HomeFeature

@MainActor
struct HomeLogicTests {
    let content = ContentStore(preview: .fixture)

    @Test func featuredQuestPrefersClaimable() {
        let snap = PlayerSnapshot(StateFixture.state())
        #expect(HomeLogic.featuredQuest(snap, content: content)?.key == "q.two")
    }

    @Test func bestMealAndJobs() {
        let snap = PlayerSnapshot(StateFixture.state())
        #expect(HomeLogic.bestMeal(snap, content: content)?.item == "cooking.stew")
        #expect(HomeLogic.runningJobs(snap).map(\.station.id) == [2])
    }

    @Test func inventoryPreviewShowsTheBiggestStacks() {
        let snap = PlayerSnapshot(StateFixture.state())
        let owned = snap.inventory.filter { $0.value > 0 }
        let top = HomeLogic.topItems(snap)
        #expect(top.count == min(owned.count, 8))
        #expect(top.map(\.qty) == Array(owned.values.sorted(by: >).prefix(8)))
        #expect(HomeLogic.topItems(snap, limit: 1).count == 1)
    }

    @Test func noMealWhenNoneOwned() {
        let none = StateFixture.state(StateFixture.json.replacingOccurrences(of: #""cooking.stew":3"#, with: #""cooking.stew":0"#))
        #expect(HomeLogic.bestMeal(PlayerSnapshot(none), content: content) == nil)
    }
}
