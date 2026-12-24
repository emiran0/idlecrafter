import APIClient
import Core
import Foundation
import Synchronization
import SwiftUI

/// Every gameplay write (BACKEND §4). Each returns `{ state, events }` (fights add `battle`).
/// Shared by all features, implemented by the app over the generated client.
public protocol GameActions: Sendable {
    func setEnabled(instance: Int64, enabled: Bool) async throws -> GameResponse
    func queueJob(station: Int64, recipe: String, count: Int64) async throws -> GameResponse
    func cancelJob(station: Int64, job: Int64) async throws -> GameResponse
    func craftEquipment(key: String, tier: Int, instance: Int64?) async throws -> GameResponse
    func equip(instance: Int64) async throws -> GameResponse
    func unequip(instance: Int64) async throws -> GameResponse
    func upgrade(instance: Int64) async throws -> GameResponse
    func sell(item: String, qty: Int64) async throws -> GameResponse
    func use(item: String, qty: Int64) async throws -> GameResponse
    func claimQuest(key: String) async throws -> GameResponse
    func fight(biome: String, difficulty: String) async throws -> GameResponse
}

extension EnvironmentValues {
    @Entry public var gameActions: any GameActions = RecordingActions()
}

extension GameStore {
    /// Runs a write and applies its response. Returns the response, or the error to show.
    @discardableResult
    public func perform(_ write: () async throws -> GameResponse) async -> Result<GameResponse, AppError> {
        do {
            let r = try await write()
            apply(r)
            return .success(r)
        } catch {
            let e = AppError(error)
            // A refused write still settled on the server: catch up quietly. One refused for
            // asking too often didn't, and asking again would only make it worse.
            if case .server(let code, _, _) = e, code != "rate_limited" { Task { await sync() } }
            return .failure(e)
        }
    }
}

/// Records calls and answers with a fixed response, or throws `failure` (tests, previews).
public final class RecordingActions: GameActions {
    public let calls = Mutex<[String]>([])
    public let response: GameResponse
    public let failure: AppError?

    public init(response: GameResponse = StateFixture.response(), failure: AppError? = nil) {
        self.response = response
        self.failure = failure
    }

    public var recorded: [String] { calls.withLock { $0 } }

    private func record(_ s: String) throws -> GameResponse {
        calls.withLock { $0.append(s) }
        if let failure { throw failure }
        return response
    }

    public func setEnabled(instance: Int64, enabled: Bool) async throws -> GameResponse { try record("enable \(instance) \(enabled)") }
    public func queueJob(station: Int64, recipe: String, count: Int64) async throws -> GameResponse { try record("queue \(station) \(recipe) \(count)") }
    public func cancelJob(station: Int64, job: Int64) async throws -> GameResponse { try record("cancel \(station) \(job)") }
    public func craftEquipment(key: String, tier: Int, instance: Int64?) async throws -> GameResponse {
        try record("craft \(key) \(tier) \(instance.map(String.init) ?? "-")")
    }
    public func equip(instance: Int64) async throws -> GameResponse { try record("equip \(instance)") }
    public func unequip(instance: Int64) async throws -> GameResponse { try record("unequip \(instance)") }
    public func upgrade(instance: Int64) async throws -> GameResponse { try record("upgrade \(instance)") }
    public func sell(item: String, qty: Int64) async throws -> GameResponse { try record("sell \(item) \(qty)") }
    public func use(item: String, qty: Int64) async throws -> GameResponse { try record("use \(item) \(qty)") }
    public func claimQuest(key: String) async throws -> GameResponse { try record("claim \(key)") }
    public func fight(biome: String, difficulty: String) async throws -> GameResponse { try record("fight \(biome) \(difficulty)") }
}
