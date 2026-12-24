import Core
import GameState
import Testing

@testable import IdleCrafter

@MainActor
struct SoundTests {
    private func events(_ types: String...) -> [GameEvent] {
        types.map { GameEvent(type: $0, fields: .object([:])) }
    }

    /// DESIGN_UI §7: made items are heard on their skill's page only; big moments anywhere.
    @Test func madeItemsAreHeardOnlyOnTheirPage() {
        #expect(AppDependencies.cue(for: events("item_produced"), hears: { _ in true }) == nil, "producers are silent")
        let made = events("item_produced", "item_crafted")
        #expect(AppDependencies.cue(for: made, hears: { _ in false }) == nil)
        #expect(AppDependencies.cue(for: made, hears: { _ in true }) == .hammer)
        #expect(AppDependencies.cue(for: made + events("item_sold"), hears: { _ in false }) == .coin)
        #expect(AppDependencies.cue(for: events("quest_completed"), hears: { _ in false }) == .claim)
    }
}
