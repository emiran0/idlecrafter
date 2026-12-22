import SwiftUI
import UIKit

/// Resolves a content key to its pixel icon (the app bridges `GameContent` and `AssetCache`).
public protocol IconProvider: Sendable {
    /// Already in memory, so the view can draw without a placeholder flash.
    @MainActor func cachedIcon(for key: String) -> UIImage?
    func icon(for key: String) async -> UIImage?
    /// Accessibility label (the entry's name).
    @MainActor func label(for key: String) -> String
}

struct NoIcons: IconProvider {
    func cachedIcon(for key: String) -> UIImage? { nil }
    func icon(for key: String) async -> UIImage? { nil }
    func label(for key: String) -> String { key }
}

extension EnvironmentValues {
    @Entry public var iconProvider: any IconProvider = NoIcons()
}

/// A game object's 32×32 pixel art, scaled without smoothing (DESIGN_UI §3). Icons only ever
/// come through here and `AssetCache`, never `AsyncImage`.
public struct PixelIcon: View {
    let key: String
    let size: CGFloat
    @Environment(\.iconProvider) private var provider
    @State private var loaded: (key: String, image: UIImage)?

    public init(key: String, size: CGFloat = 64) {
        self.key = key
        self.size = size
    }

    public var body: some View {
        let image = loaded.flatMap { $0.key == key ? $0.image : nil } ?? provider.cachedIcon(for: key)
        Group {
            if let image {
                Image(uiImage: image).resizable().interpolation(.none)
            } else {
                NotchedRect(step: size / 16)
                    .fill(Palette.textSecondary.opacity(0.12))
            }
        }
        .frame(width: size, height: size)
        .accessibilityElement()
        .accessibilityLabel(Text(verbatim: provider.label(for: key)))
        .task(id: key) {
            guard loaded?.key != key else { return }
            // Also when it is cached by now: another icon with the same key may have loaded it
            // after this one was drawn as a placeholder, and nothing else would redraw it.
            if let image = provider.cachedIcon(for: key) {
                loaded = (key, image)
            } else if let image = await provider.icon(for: key), !Task.isCancelled {
                loaded = (key, image)
            }
        }
    }
}
