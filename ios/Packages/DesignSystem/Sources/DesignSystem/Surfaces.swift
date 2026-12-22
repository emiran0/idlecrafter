import SwiftUI

// The Workshop's surfaces (DESIGN_UI §5): stepped pixel corners and hard bevels, never
// rounded rectangles, capsules or blur.

/// A rectangle whose corners are cut in two pixel steps.
public struct NotchedRect: InsettableShape {
    let step: CGFloat
    var inset: CGFloat = 0

    public init(step: CGFloat = 3) {
        self.step = step
    }

    public func inset(by amount: CGFloat) -> NotchedRect {
        var s = self
        s.inset += amount
        return s
    }

    public func path(in rect: CGRect) -> Path {
        let r = rect.insetBy(dx: inset, dy: inset)
        guard r.width > 0, r.height > 0 else { return Path() }
        let s = min(step, r.width / 4, r.height / 4)
        var p = Path()
        p.move(to: CGPoint(x: r.minX + 2 * s, y: r.minY))
        p.addLines([
            CGPoint(x: r.minX + 2 * s, y: r.minY),
            CGPoint(x: r.maxX - 2 * s, y: r.minY), CGPoint(x: r.maxX - 2 * s, y: r.minY + s),
            CGPoint(x: r.maxX - s, y: r.minY + s), CGPoint(x: r.maxX - s, y: r.minY + 2 * s),
            CGPoint(x: r.maxX, y: r.minY + 2 * s),
            CGPoint(x: r.maxX, y: r.maxY - 2 * s), CGPoint(x: r.maxX - s, y: r.maxY - 2 * s),
            CGPoint(x: r.maxX - s, y: r.maxY - s), CGPoint(x: r.maxX - 2 * s, y: r.maxY - s),
            CGPoint(x: r.maxX - 2 * s, y: r.maxY),
            CGPoint(x: r.minX + 2 * s, y: r.maxY), CGPoint(x: r.minX + 2 * s, y: r.maxY - s),
            CGPoint(x: r.minX + s, y: r.maxY - s), CGPoint(x: r.minX + s, y: r.maxY - 2 * s),
            CGPoint(x: r.minX, y: r.maxY - 2 * s),
            CGPoint(x: r.minX, y: r.minY + 2 * s), CGPoint(x: r.minX + s, y: r.minY + 2 * s),
            CGPoint(x: r.minX + s, y: r.minY + s), CGPoint(x: r.minX + 2 * s, y: r.minY + s),
        ])
        p.closeSubpath()
        return p
    }
}

/// What a panel is made of.
public enum PanelStyle: Sendable {
    case wood
    case iron
    /// Sunken: slots, fields, rows inside a panel.
    case well
    /// Outlined in ember: selected or asking for attention.
    case lit

    var face: Color {
        switch self {
        case .wood, .lit: Palette.surfaceRaised
        case .iron: Palette.iron
        case .well: Palette.well
        }
    }

    /// Top and bottom bevel (swapped for a sunken surface).
    var bevel: (top: Color, bottom: Color) {
        switch self {
        case .wood: (Palette.woodLight, Palette.woodDark)
        case .iron: (Palette.ironLight, Palette.ironDark)
        case .well: (Palette.outline, Palette.woodLight.opacity(0.55))
        case .lit: (Palette.accentLight, Palette.accentDark)
        }
    }
}

/// A bevelled, notched face.
struct PanelFace: View {
    let style: PanelStyle
    var step: CGFloat = 3

    var body: some View {
        let shape = NotchedRect(step: step)
        ZStack {
            shape.fill(style == .lit ? Palette.accent : Palette.outline)
            shape.inset(by: 2).fill(style.bevel.bottom)
            shape.fill(style.bevel.top).padding(.init(top: 2, leading: 2, bottom: 4, trailing: 2))
            shape.fill(style.face).padding(.init(top: 4, leading: 2, bottom: 4, trailing: 2))
        }
        .accessibilityHidden(true)
    }
}

extension View {
    /// Puts the view on a panel, filling the width.
    public func panel(_ style: PanelStyle = .wood, padding: CGFloat = 14) -> some View {
        self
            .padding(padding)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(PanelFace(style: style))
    }

    /// The same face at the view's own size (badges, slots, icon buttons).
    public func plate(_ style: PanelStyle = .iron, step: CGFloat = 2) -> some View {
        background(PanelFace(style: style, step: step))
    }
}

/// The workshop's plank wall, drawn once behind every screen.
public struct PlankWall: View {
    public init() {}

    public var body: some View {
        Canvas(rendersAsynchronously: false) { ctx, size in
            ctx.fill(Path(CGRect(origin: .zero, size: size)), with: .color(Palette.surface))
            let plank: CGFloat = 60
            var row = 0
            var y: CGFloat = 0
            while y < size.height {
                let tone = Noise.unit(row, 1)
                ctx.fill(
                    Path(CGRect(x: 0, y: y, width: size.width, height: plank)),
                    with: .color(.black.opacity(0.16 * tone)))
                ctx.fill(Path(CGRect(x: 0, y: y, width: size.width, height: 2)), with: .color(Palette.woodLight.opacity(0.18)))
                ctx.fill(Path(CGRect(x: 0, y: y + plank - 2, width: size.width, height: 2)), with: .color(.black.opacity(0.35)))
                // The end of a board, with its nail.
                let seam = (size.width * (0.15 + 0.7 * Noise.unit(row, 2)) / 2).rounded() * 2
                ctx.fill(Path(CGRect(x: seam, y: y, width: 2, height: plank)), with: .color(.black.opacity(0.35)))
                ctx.fill(Path(CGRect(x: seam + 8, y: y + 12, width: 4, height: 4)), with: .color(Palette.iron.opacity(0.8)))
                for g in 0..<4 {
                    let gx = (size.width * Noise.unit(row, 10 + g)).rounded()
                    let gy = y + 10 + (CGFloat(g) * 11).rounded()
                    ctx.fill(
                        Path(CGRect(x: gx, y: gy, width: 30 + 70 * Noise.unit(row, 20 + g), height: 2)),
                        with: .color(.black.opacity(0.13)))
                }
                y += plank
                row += 1
            }
        }
        .ignoresSafeArea()
        .accessibilityHidden(true)
    }
}

/// Repeatable pseudo-random numbers for decoration (no global generator, so redraws match).
enum Noise {
    static func unit(_ a: Int, _ b: Int) -> Double {
        var h = UInt64(bitPattern: Int64(a &* 73_856_093 ^ b &* 19_349_663)) &+ 0x9E37_79B9_7F4A_7C15
        h = (h ^ (h >> 30)) &* 0xBF58_476D_1CE4_E5B9
        h = (h ^ (h >> 27)) &* 0x94D0_49BB_1331_11EB
        h ^= h >> 31
        return Double(h % 10_000) / 10_000
    }
}

/// A riveted iron plate naming the part of the screen below it.
public struct SectionPlate: View {
    let title: Text

    public init(_ title: LocalizedStringKey) {
        self.title = Text(title)
    }

    public init(text: Text) {
        title = text
    }

    public var body: some View {
        HStack(spacing: 8) {
            rivet
            title
                .font(Typography.display(16, relativeTo: .headline))
                .foregroundStyle(Palette.textPrimary)
                .accessibilityAddTraits(.isHeader)
            rivet
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .plate(.iron)
    }

    private var rivet: some View {
        Rectangle().fill(Palette.ironLight).frame(width: 4, height: 4)
            .overlay(alignment: .bottomTrailing) { Rectangle().fill(Palette.ironDark).frame(width: 2, height: 2) }
            .accessibilityHidden(true)
    }
}

/// A titled group: the plate overlaps the top edge of its panel.
public struct GameSection<Content: View>: View {
    let title: Text?
    let style: PanelStyle
    let content: Content

    public init(_ title: LocalizedStringKey, style: PanelStyle = .wood, @ViewBuilder content: () -> Content) {
        self.init(text: Text(title), style: style, content: content)
    }

    public init(text: Text? = nil, style: PanelStyle = .wood, @ViewBuilder content: () -> Content) {
        title = text
        self.style = style
        self.content = content()
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: -10) {
            if let title {
                SectionPlate(text: title).padding(.leading, 10).zIndex(1)
            }
            VStack(alignment: .leading, spacing: 10) { content }
                .padding(.top, title == nil ? 0 : 10)
                .panel(style)
        }
    }
}

/// A groove between rows of a panel.
public struct Groove: View {
    public init() {}

    public var body: some View {
        VStack(spacing: 0) {
            Rectangle().fill(Palette.woodDark).frame(height: 2)
            Rectangle().fill(Palette.woodLight.opacity(0.5)).frame(height: 1)
        }
        .accessibilityHidden(true)
    }
}
