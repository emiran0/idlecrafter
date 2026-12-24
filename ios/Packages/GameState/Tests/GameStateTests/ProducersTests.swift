import Core
import Foundation
import GameContent
import Testing

import GameState

/// Producer groups, their status, and a skill's items by type.
@MainActor
struct ProducersTests {
    /// The fixture's pick as a drill: every roll takes two bars.
    private static let drill: ContentStore = {
        let json = String(decoding: try! JSONEncoder().encode(ContentBundle.fixture), as: UTF8.self)
        var bundle = try! JSONDecoder().decode(JSONValue.self, from: Data(json.utf8))
        guard case .object(var root) = bundle, case .object(var entries)? = root["entries"] else { fatalError() }
        entries["producer"] = try! JSONDecoder().decode(JSONValue.self, from: Data(#"""
            [{"equipment":"mining.pick","tier":1,"tick_seconds":5,"storage_cap":500,"inputs":{"mining.bar":2},
              "outputs":[{"item":"mining.stone","chance":0.5,"qty":1},{"item":"mining.ore","chance":0.25,"qty":1}]}]
            """#.utf8))
        root["entries"] = .object(entries)
        bundle = .object(root)
        return ContentStore(preview: try! JSONDecoder().decode(ContentBundle.self, from: JSONEncoder().encode(bundle)))
    }()

    private func snapshot(_ edit: (inout StateView) -> Void = { _ in }) -> PlayerSnapshot {
        var s = StateFixture.state()
        edit(&s)
        return PlayerSnapshot(s, receivedAt: s.serverTime)
    }

    private func status(_ snap: PlayerSnapshot, _ content: ContentStore) -> ProducerStatus {
        Producers.status(snap.instance(1)!, snapshot: snap, content: content, now: snap.raw.serverTime)
    }

    @Test func piecesOfAKindAreOneGroup() throws {
        let content = ContentStore(preview: .fixture)
        let snap = snapshot { s in
            var second = s.instances[0]
            second.id = 8
            second.readyAt = s.serverTime.addingTimeInterval(30)
            s.instances.append(second)
        }
        let groups = Producers.groups(snap, content: content, category: "mining")
        #expect(groups.map(\.key) == ["mining.pick"])
        let group = try #require(groups.first)
        #expect(group.pieces.map(\.id) == [1, 8])
        #expect(group.ready(at: snap.raw.serverTime).map(\.id) == [1])
        #expect(group.nextReady(after: snap.raw.serverTime) == snap.raw.serverTime.addingTimeInterval(30))
        #expect(Producers.groups(snap, content: content, category: "cooking").isEmpty)
    }

    @Test func statusTellsWhyNothingComes() {
        let plain = ContentStore(preview: .fixture)
        #expect(status(snapshot(), plain) == .working)
        #expect(status(snapshot { $0.instances[0].enabled = false }, plain) == .off)
        #expect(status(snapshot { $0.instances[0].readyAt = $0.serverTime.addingTimeInterval(5) }, plain) == .beingCrafted)
        #expect(status(snapshot { s in
            s.inventory.additionalProperties["mining.stone"] = 500
        }, plain) == .working, "ore still fits")
        #expect(status(snapshot { s in
            s.inventory.additionalProperties["mining.stone"] = 500
            s.inventory.additionalProperties["mining.ore"] = 500
        }, plain) == .full)

        #expect(status(snapshot(), Self.drill) == .missing("mining.bar"))
        #expect(status(snapshot { $0.inventory.additionalProperties["mining.bar"] = 1 }, Self.drill) == .missing("mining.bar"), "too little for a roll")
        #expect(status(snapshot { $0.inventory.additionalProperties["mining.bar"] = 2 }, Self.drill) == .working)
    }

    @Test func cyclesAddUpThePiecesThatAreOn() {
        var one = snapshot().instance(1)!
        one.tickSeconds = nil
        var two = one
        two.id = 8
        func cycles(_ pieces: [InstanceView]) -> [Producers.Cycle] { Producers.cycles(pieces, content: Self.drill) }
        func used(_ pieces: [InstanceView]) -> [Int64] { cycles(pieces).flatMap(\.uses).map(\.qty) }
        #expect(cycles([one]).map(\.seconds) == [5])
        #expect(cycles([one]).first?.uses == [.init(item: "mining.bar", qty: 2)])
        #expect(cycles([one]).first?.makes.isEmpty == true, "only what is certain")
        #expect(used([one, two]) == [4])
        two.enabled = false
        #expect(used([one, two]) == [2], "only what is running")
        one.enabled = false
        #expect(used([one, two]) == [4], "all of it while everything is off")
        two.tickSeconds = 10
        #expect(cycles([one, two]).map(\.seconds) == [5, 10], "different speeds stay apart")
        #expect(used([one, two]) == [2, 2])
    }

    @Test func balanceCountsEveryRunningProducer() throws {
        let snap = snapshot { s in
            s.instances[0].usesPerMinute = .init(additionalProperties: ["mining.bar": 24])
            var maker = s.instances[0]
            maker.id = 8
            maker.usesPerMinute = nil
            maker.makesPerMinute = .init(additionalProperties: ["mining.bar": 6])
            var off = maker
            off.id = 9
            off.enabled = false
            s.instances += [maker, off]
        }
        let b = try #require(Producers.balance("mining.bar", snapshot: snap))
        #expect(b.makes == 6 && b.uses == 24)
        #expect(Producers.balance("mining.stone", snapshot: snap) == nil)
    }

    @Test func itemsByType() {
        let content = ContentStore(preview: .fixture)
        let snap = snapshot { $0.inventory.additionalProperties["mining.bar"] = 90 }
        let types = ItemGroups.types(snap, content: content, category: "mining")
        #expect(types.map(\.tag) == ["rock", "ore", "", "quest_material"], "content order; untagged items too")
        #expect(types.first?.items == [.init(key: "mining.stone", qty: 42)])
        #expect(ItemGroups.types(snap, content: content, category: "mining", search: "sto").map(\.tag) == ["rock"])
        #expect(ItemGroups.types(snap, content: content, category: "combat").isEmpty)
    }
}
