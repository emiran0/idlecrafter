import APIClient
import Core
import Foundation
import GameState
import Observation

public typealias BiomesView = Components.Schemas.BiomesView
public typealias BiomeView = Components.Schemas.BiomeView
public typealias DifficultyView = Components.Schemas.DifficultyView

/// `GET /v1/combat/biomes` (live unlocks and energy costs; names come from content).
public protocol CombatService: Sendable {
    func biomes() async throws -> BiomesView
}

/// A fight's stored report (`BattleView`, GAME_DESIGN §7), decoded for the replay.
public struct BattleReport: Sendable, Equatable {
    public struct Entry: Sendable, Equatable, Identifiable {
        public let id: Int
        public let turn: Int
        public let actor: String
        public let target: String
        public let action: String
        public let value: Int64
        public let hp: Int64
    }

    /// The stored battle's id (each fight has its own, even with an identical log).
    public let id: String
    public let biome: String
    public let difficulty: String
    public let monster: String
    public let energySpent: Int64
    public let gold: Int64
    public let items: [String: Int64]
    public let xp: Int64
    public let won: Bool
    public let turns: Int
    public let playerHP: Int64
    public let monsterHP: Int64
    public let playerMaxHP: Int64
    public let monsterMaxHP: Int64
    public let entries: [Entry]

    public init?(_ v: JSONValue) {
        guard let log = v["log"], let monster = v["monster"]?.stringValue else { return nil }
        id = v["id"]?.stringValue ?? UUID().uuidString
        biome = v["biome"]?.stringValue ?? ""
        difficulty = v["difficulty"]?.stringValue ?? ""
        self.monster = monster
        energySpent = v["energy_spent"]?.int64Value ?? 0
        gold = v["gold"]?.int64Value ?? 0
        items = (v["items"]?.objectValue ?? [:]).compactMapValues(\.int64Value)
        xp = v["xp"]?.int64Value ?? 0
        won = log["won"]?.boolValue ?? false
        turns = Int(log["turns"]?.int64Value ?? 0)
        playerHP = log["player_hp"]?.int64Value ?? 0
        monsterHP = log["monster_hp"]?.int64Value ?? 0
        let list = (log["entries"]?.arrayValue ?? []).enumerated().map { i, e in
            Entry(
                id: i, turn: Int(e["turn"]?.int64Value ?? 0), actor: e["actor"]?.stringValue ?? "",
                target: e["target"]?.stringValue ?? "", action: e["action"]?.stringValue ?? "",
                value: e["value"]?.int64Value ?? 0, hp: e["hp"]?.int64Value ?? 0)
        }
        entries = list
        // Older reports have no max HP (D44): the highest HP seen is the best guess.
        let endPlayer = playerHP, endMonster = monsterHP
        func seen(_ side: String, _ end: Int64) -> Int64 {
            max(list.filter { $0.target == side }.map(\.hp).max() ?? 0, end, 1)
        }
        let storedPlayer = log["player_max_hp"]?.int64Value ?? 0
        let storedMonster = log["monster_max_hp"]?.int64Value ?? 0
        playerMaxHP = storedPlayer > 0 ? storedPlayer : seen("player", endPlayer)
        monsterMaxHP = storedMonster > 0 ? storedMonster : seen("monster", endMonster)
    }

    public init?(_ battle: Components.Schemas.BattleView?) {
        guard let battle else { return nil }
        guard case .object(var fields) = JSONValue(battle.value1) else { return nil }
        fields["id"] = .string(battle.value2.id)
        self.init(JSONValue.object(fields))
    }

    /// HP of each side after the first `count` log entries (for the replay).
    public func hp(after count: Int) -> (player: Int64, monster: Int64) {
        var p = playerMaxHP, m = monsterMaxHP
        for e in entries.prefix(count) {
            if e.target == "player" { p = e.hp } else { m = e.hp }
        }
        return (p, m)
    }
}

/// The Combat tab's state: biomes and the last fight.
@MainActor
@Observable
public final class CombatModel {
    public private(set) var biomes: BiomesView?
    public private(set) var loadError: String?
    public private(set) var lastBattle: BattleReport?
    /// A fight is being asked for or played back: big announcements wait until it's over, so
    /// they don't give the result away.
    public var isReplaying = false
    /// Chosen difficulty per biome.
    public var difficulty: [String: String] = [:]

    /// Fights. Gear has its own runner, so a refused fight never shows in the loadout.
    @ObservationIgnored public let runner: ActionRunner
    @ObservationIgnored public let gear: ActionRunner
    @ObservationIgnored private let service: any CombatService

    public init(service: any CombatService, runner: ActionRunner) {
        self.service = service
        self.runner = runner
        gear = ActionRunner(store: runner.store, actions: runner.actions)
    }

    public func load() async {
        do {
            biomes = try await service.biomes()
            loadError = nil
        } catch {
            loadError = AppError(error).shown ?? loadError
        }
    }

    /// What unlocks and energy costs depend on. Energy itself doesn't: a fight leaves the list
    /// as it was, unless it brought a level.
    public struct Conditions: Equatable {
        let levels: [String: Int64]
        let quests: Set<String>
        let effects: [EffectView]

        public init?(_ snapshot: PlayerSnapshot?) {
            guard let snapshot else { return nil }
            levels = snapshot.raw.categories.additionalProperties.mapValues { Int64($0.level) }
            quests = snapshot.claimedQuests
            effects = snapshot.effects
        }
    }

    /// The energy a fight costs, as far as the loaded list tells.
    public func energyCost(biome: String, difficulty: String) -> Int? {
        biomes?.biomes.first { $0.key == biome }?.difficulties.first { $0.key == difficulty }.map { Int($0.energyCost) }
    }

    public func selectedDifficulty(_ biome: BiomeView) -> DifficultyView? {
        let chosen = difficulty[biome.key]
        return biome.difficulties.first { $0.key == chosen && $0.unlocked }
            ?? biome.difficulties.first(where: \.unlocked)
    }

    /// Fights and returns the report (nil after showing an error).
    public func fight(biome: String, difficulty: String) async -> BattleReport? {
        isReplaying = true
        guard let r = await runner.run("fight", { try await $0.fight(biome: biome, difficulty: difficulty) }) else {
            isReplaying = false
            return nil
        }
        // Biomes reload when their conditions change (CombatView).
        lastBattle = BattleReport(r.battle)
        if lastBattle == nil { isReplaying = false }
        return lastBattle
    }

    public func reset() {
        biomes = nil
        loadError = nil
        runner.error = nil
        gear.error = nil
        lastBattle = nil
        isReplaying = false
        difficulty = [:]
    }
}
