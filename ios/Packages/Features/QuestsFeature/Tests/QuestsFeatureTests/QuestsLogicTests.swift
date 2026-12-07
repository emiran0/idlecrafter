import GameContent
import GameState
import Testing

import QuestsFeature

@MainActor
struct QuestsLogicTests {
    let content = ContentStore(preview: .fixture)

    @Test func sectionsByGroup() {
        let s = QuestsLogic.sections(PlayerSnapshot(StateFixture.state()), content: content)
        #expect(s.map(\.group.key) == ["tutorial"], "guide has nothing open or claimed")
        #expect(s[0].open.map(\.key) == ["q.two"])
        #expect(s[0].claimed == ["q.one"])
    }

    @Test func labelsAndRewards() throws {
        let q = try #require(content.quest("q.one"))
        #expect(QuestText.label(q.objectives[0], content: content) == "Craft Pick")
        #expect(QuestText.rewards(q, content: content) == ["10 gold", "50 Mining XP"])
    }

    @Test func claimGoesThroughTheRunner() async {
        let actions = RecordingActions()
        let runner = ActionRunner(store: GameStore(service: FixedStateService()), actions: actions)
        await runner.run("claim") { try await $0.claimQuest(key: "q.two") }
        #expect(actions.recorded == ["claim q.two"])
        #expect(QuestsLogic.readyCount(PlayerSnapshot(StateFixture.state())) == 0)
    }
}
