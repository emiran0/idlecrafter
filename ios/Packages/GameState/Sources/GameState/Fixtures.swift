import APIClient
import Foundation

/// A state that matches `ContentBundle.fixture`, for previews and tests.
public enum StateFixture {
    public static let json = #"""
    {"server_time":"2027-01-01T12:00:00Z","settled_at":"2027-01-01T12:00:00Z","gold":120,"energy":40,"energy_max":100,
     "inventory":{"mining.stone":42,"mining.ore":7,"cooking.stew":3,"quest.gem":1},
     "categories":{"mining":{"xp":150,"level":2,"level_xp":100,"next_level_xp":300},"cooking":{"xp":0,"level":1,"level_xp":0,"next_level_xp":50},"combat":{"xp":20,"level":1,"level_xp":0,"next_level_xp":null}},
     "instances":[
       {"id":1,"key":"mining.pick","tier":1,"upgrade_level":0,"ready_at":"2027-01-01T11:00:00Z","enabled":true,
        "next_tick_at":"2027-01-01T12:00:03Z","tick_seconds":5,"queue":[]},
       {"id":2,"key":"mining.forge","tier":1,"upgrade_level":0,"ready_at":"2027-01-01T11:00:00Z","enabled":false,
        "queue":[{"id":9,"recipe":"mining.bar","count":3,"done":1,"unit_seconds":4,"unit_started_at":"2027-01-01T11:59:58Z",
                  "inputs":{"mining.ore":2},"outputs":{"mining.bar":1}}]},
       {"id":3,"key":"combat.sword","tier":1,"upgrade_level":1,"ready_at":"2027-01-01T11:00:00Z","enabled":false,"queue":[],
        "next_upgrade":{"level":2,"gold":80,"items":{"mining.bar":7}}}],
     "equipped":{"weapon":3},
     "effects":[],
     "quests":{"open":[{"key":"q.two","unlocked_at":"2027-01-01T11:00:00Z","ready":false,"goals":[{"current":10,"target":25}]}],
               "claimed":["q.one"]},
     "achievements":{"mining.digger":1},
     "stats":{"produced:mining.stone":60},
     "rank":{"total_level":4,"total_xp":170,"reached_at":"2027-01-01T11:30:00Z"},
     "combat_stats":{"hp":55,"attack":11.4,"defence":2.5,"speed":3,"crit_chance":0.05,"crit_mult":1.5}}
    """#

    public static func state(_ text: String = json) -> StateView {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        // A literal written above; decoding can't fail unless it is edited badly.
        return try! decoder.decode(StateView.self, from: Data(text.utf8))
    }

    public static func response(_ text: String = json, events: String = "[]") -> GameResponse {
        let body = #"{"state":\#(text),"events":\#(events)}"#
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return try! decoder.decode(GameResponse.self, from: Data(body.utf8))
    }
}

/// A `StateService` that returns a fixed response (previews, tests).
public struct FixedStateService: StateService {
    public let response: GameResponse
    public init(_ response: GameResponse = StateFixture.response()) { self.response = response }
    public func state() async throws -> GameResponse { response }
}
