import Core
import DesignSystem
import Foundation
import Observation
import SwiftUI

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
        // A new try: the same refusal again shows (and is timed) as a new one.
        error = nil
        let actions = actions
        switch await store.perform({ try await write(actions) }) {
        case .success(let r):
            error = nil
            return r
        case .failure(let e):
            guard let message = e.shown else { return nil }
            error = message
            Feedback.shared.play(.refuse)
            return nil
        }
    }
}

/// Shows why a write was refused at the bottom of the screen, wherever it is scrolled to. A
/// tap or a few seconds put it away, and it never follows the player to another screen.
private struct ActionErrors: ViewModifier {
    let runner: ActionRunner
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        content
            .overlay(alignment: .bottom) {
                if let error = runner.error {
                    Button { runner.error = nil } label: { ErrorBanner(error) }
                        .buttonStyle(.card)
                        .padding(14)
                        .frame(maxWidth: 720)
                        .transition(reduceMotion ? .opacity : .move(edge: .bottom).combined(with: .opacity))
                        .task(id: error) {
                            try? await Task.sleep(for: .seconds(6))
                            if !Task.isCancelled { runner.error = nil }
                        }
                }
            }
            .animation(.easeOut(duration: 0.2), value: runner.error)
            .clearsErrors(of: runner)
    }
}

extension View {
    /// See `ActionErrors`. For screens that don't place the banner themselves.
    public func showsErrors(of runner: ActionRunner) -> some View { modifier(ActionErrors(runner: runner)) }

    /// Forgets the last refusal when the screen comes and goes: it belongs to where it happened.
    public func clearsErrors(of runner: ActionRunner) -> some View {
        onAppear { runner.error = nil }.onDisappear { runner.error = nil }
    }
}
