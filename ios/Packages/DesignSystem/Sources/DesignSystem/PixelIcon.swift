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
    @State private var loaded: UIImage?

    public init(key: String, size: CGFloat = 64) {
        self.key = key
        self.size = size
    }

    public var body: some View {
        let image = loaded ?? provider.cachedIcon(for: key)
        Group {
            if let image {
                Image(uiImage: image).resizable().interpolation(.none)
            } else {
                RoundedRectangle(cornerRadius: size / 8)
                    .fill(Palette.textSecondary.opacity(0.15))
            }
        }
        .frame(width: size, height: size)
        .accessibilityElement()
        .accessibilityLabel(Text(verbatim: provider.label(for: key)))
        .task(id: key) {
            if loaded == nil, provider.cachedIcon(for: key) == nil {
                loaded = await provider.icon(for: key)
            }
        }
    }
}
