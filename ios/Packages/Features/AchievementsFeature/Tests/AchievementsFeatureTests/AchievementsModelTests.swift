import Foundation
import GameContent
import Testing

import AchievementsFeature

private let json = #"""
[{"key":"mining.digger","category":"mining","stat":"produced:mining.stone","value":60,"tiers_reached":1,
  "tiers":[{"at":10,"xp":5},{"at":100,"xp":50}],"next_at":100},
 {"key":"mining.done","category":"mining","stat":"x","value":5,"tiers_reached":1,"tiers":[{"at":1,"xp":1}]},
 {"key":"cooking.chef","category":"cooking","stat":"y","value":0,"tiers_reached":0,"tiers":[{"at":4,"xp":1}],"next_at":4}]
"""#

private struct Stub: AchievementsService {
    func list() async throws -> [AchievementView] {
        try JSONDecoder().decode([AchievementView].self, from: Data(json.utf8))
    }
}

@MainActor
struct AchievementsModelTests {
    @Test func progressAndGrouping() async {
        let model = AchievementsModel(service: Stub())
        await model.load()
        let list = model.achievements ?? []
        #expect(AchievementsModel.progress(list[0]) == 50.0 / 90.0, "from tier 1 (10) to tier 2 (100)")
        #expect(AchievementsModel.progress(list[1]) == 1)
        #expect(AchievementsModel.progress(list[2]) == 0)
        let groups = model.grouped(content: ContentStore(preview: .fixture))
        #expect(groups.map(\.category) == ["mining", "cooking"])
        #expect(groups[0].items.map(\.key) == ["mining.done", "mining.digger"], "finished first")
    }
}
