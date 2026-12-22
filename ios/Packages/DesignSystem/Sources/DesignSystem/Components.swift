import SwiftUI

/// An inline error message.
public struct ErrorBanner: View {
    let message: String

    public init(_ message: String) {
        self.message = message
    }

    public var body: some View {
        MessageStrip(text: Text(verbatim: message), glyph: .warning, tint: Palette.danger)
    }
}

/// A neutral notice ("Code sent", "Password changed").
public struct NoticeBanner: View {
    let message: Text

    public init(_ message: LocalizedStringKey) {
        self.message = Text(message)
    }

    public init(verbatim message: String) {
        self.message = Text(verbatim: message)
    }

    public var body: some View {
        MessageStrip(text: message, glyph: .check, tint: Palette.success)
    }
}

private struct MessageStrip: View {
    let text: Text
    let glyph: Glyph
    let tint: Color

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            GlyphIcon(glyph, size: 18)
            text.frame(maxWidth: .infinity, alignment: .leading)
        }
        .font(.game(.callout))
        .foregroundStyle(tint)
        .padding(.leading, 6)
        .panel(.well, padding: 10)
        .overlay(alignment: .leading) {
            Rectangle().fill(tint).frame(width: 4).padding(.vertical, 8).padding(.leading, 4)
        }
        .accessibilityElement(children: .combine)
    }
}

/// Text fields: a sunken slot.
public struct FieldStyle: ViewModifier {
    public init() {}

    public func body(content: Content) -> some View {
        content
            .font(.game(.body))
            .foregroundStyle(Palette.textPrimary)
            .padding(.horizontal, 14)
            .frame(minHeight: 50)
            .plate(.well, step: 3)
    }
}

extension View {
    public func fieldStyle() -> some View { modifier(FieldStyle()) }
}
