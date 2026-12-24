import SwiftUI
import UIKit

/// The app's own 16×16 pixel symbols (`ios/art/glyphs.toml`), for controls and navigation.
/// Game objects come from content through `PixelIcon` instead.
public enum Glyph: String, CaseIterable, Sendable {
    case home, skills, combat, market, social
    case coin, energy, bag, lock, clock, gear, star, heart, meal, trophy, book, quest, dice, hammer, shield
    case left, right, up, down, check, close, plus, minus, warning, info, search, redo, send, chat
    case person, people, sound, haptics, exit, delete

    @MainActor package var image: UIImage? { BundledArt.image(rawValue) }
}

/// Bundled pictures by file name, decoded once.
@MainActor
package enum BundledArt {
    private static var cache: [String: UIImage] = [:]

    package static func image(_ name: String) -> UIImage? {
        if let hit = cache[name] { return hit }
        guard let url = Bundle.module.url(forResource: name, withExtension: "png"),
              let image = UIImage(contentsOfFile: url.path)
        else { return nil }
        cache[name] = image
        return image
    }
}

/// A glyph, drawn without smoothing. Decorative: the control around it carries the label.
public struct GlyphIcon: View {
    let glyph: Glyph
    @ScaledMetric private var size: CGFloat

    public init(_ glyph: Glyph, size: CGFloat = 20) {
        self.glyph = glyph
        _size = ScaledMetric(wrappedValue: size, relativeTo: .body)
    }

    public var body: some View {
        Group {
            if let image = glyph.image {
                Image(uiImage: image).resizable().interpolation(.none)
            } else {
                Color.clear
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

/// Text with a glyph in front.
public struct GlyphLabel: View {
    let title: Text
    let glyph: Glyph
    let size: CGFloat

    public init(_ title: LocalizedStringKey, _ glyph: Glyph, size: CGFloat = 20) {
        self.init(text: Text(title), glyph, size: size)
    }

    public init(text: Text, _ glyph: Glyph, size: CGFloat = 20) {
        title = text
        self.glyph = glyph
        self.size = size
    }

    public var body: some View {
        HStack(spacing: 8) {
            GlyphIcon(glyph, size: size)
            title
        }
        .accessibilityElement(children: .combine)
    }
}

/// The bundled sprites that aren't content: the player.
public struct HeroSprite: View {
    let size: CGFloat

    public init(size: CGFloat = 96) {
        self.size = size
    }

    public var body: some View {
        Group {
            if let image = BundledArt.image("hero") {
                Image(uiImage: image).resizable().interpolation(.none)
            } else {
                Color.clear
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}
