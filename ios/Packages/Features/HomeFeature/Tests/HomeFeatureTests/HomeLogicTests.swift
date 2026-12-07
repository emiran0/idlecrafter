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

    @Test func noMealWhenNoneOwned() {
        let none = StateFixture.state(StateFixture.json.replacingOccurrences(of: #""cooking.stew":3"#, with: #""cooking.stew":0"#))
        #expect(HomeLogic.bestMeal(PlayerSnapshot(none), content: content) == nil)
    }
}
