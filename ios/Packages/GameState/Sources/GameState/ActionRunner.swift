import Core
import DesignSystem
import Foundation
import Observation

/// Busy flags and the error to show for a screen's gameplay writes. One write per id at a time
/// (a double tap never sends twice); the response goes through `GameStore.apply`.
@MainActor
@Observable
public final class ActionRunner {
    public private(set) var busy: Set<String> = []
    public var error: String?

    @ObservationIgnored public let store: GameStore
    @ObservationIgnored public let actions: any GameActions

    public init(store: GameStore, actions: any GameActions) {
        self.store = store
        self.actions = actions
    }

    public func isBusy(_ id: String) -> Bool { busy.contains(id) }

    /// Returns the response, or `nil` after showing the error.
    @discardableResult
    public func run(_ id: String, _ write: @escaping (any GameActions) async throws -> GameResponse) async -> GameResponse? {
        guard !busy.contains(id) else { return nil }
        busy.insert(id)
        defer { busy.remove(id) }
        let actions = actions
        switch await store.perform({ try await write(actions) }) {
        case .success(let r):
            error = nil
            return r
        case .failure(let e):
            error = e.message
            Feedback.shared.play(.refuse)
            return nil
        }
    }
}
