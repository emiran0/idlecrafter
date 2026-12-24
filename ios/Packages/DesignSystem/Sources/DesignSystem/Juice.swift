import Observation
import SwiftUI

// Small effects tied to real events (DESIGN_UI §7): coins flying to the purse, sparks, items
// popping out of a bench. With Reduce Motion they are skipped; the numbers still change.

/// A screen's effects. `GameScreen` puts one in the environment and draws it on top.
@MainActor
@Observable
public final class Juice {
    struct Coin: Identifiable {
        let id = UUID()
        let from: CGPoint
        let to: CGPoint
        let delay: Double
        let bend: CGFloat
    }

    fileprivate(set) var coins: [Coin] = []
    /// Where the screen shows its gold, in global coordinates.
    @ObservationIgnored fileprivate var purse: CGPoint?
    /// Bumped when coins land, so the purse can bounce.
    public private(set) var landed = 0

    public init() {}

    /// Coins from `point` (global) to the purse. Nothing without a purse on screen.
    public func payOut(from point: CGPoint, count: Int = 9) {
        guard let purse, coins.isEmpty else { return }
        coins = (0..<count).map { i in
            Coin(
                from: point, to: purse, delay: Double(i) * 0.045,
                bend: CGFloat(Noise.unit(i, 7) - 0.5) * 160)
        }
        Task {
            try? await Task.sleep(for: .milliseconds(650))
            landed += 1
            try? await Task.sleep(for: .milliseconds(550))
            coins = []
        }
    }
}

struct JuiceLayer: View {
    let juice: Juice
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        GeometryReader { g in
            let origin = g.frame(in: .global).origin
            if !reduceMotion {
                ForEach(juice.coins) { c in FlyingCoin(coin: c, origin: origin) }
            }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

private struct FlyingCoin: View {
    let coin: Juice.Coin
    let origin: CGPoint
    @State private var progress = 0.0

    var body: some View {
        GlyphIcon(.coin, size: 20)
            .position(x: 0, y: 0)
            .modifier(Arc(progress: progress, from: local(coin.from), to: local(coin.to), bend: coin.bend))
            .opacity(progress >= 1 ? 0 : 1)
            .onAppear {
                withAnimation(.easeIn(duration: 0.6).delay(coin.delay)) { progress = 1 }
            }
    }

    private func local(_ p: CGPoint) -> CGPoint { CGPoint(x: p.x - origin.x, y: p.y - origin.y) }
}

private struct Arc: GeometryEffect {
    var progress: Double
    let from: CGPoint
    let to: CGPoint
    let bend: CGFloat

    var animatableData: Double {
        get { progress }
        set { progress = newValue }
    }

    func effectValue(size: CGSize) -> ProjectionTransform {
        let lift = sin(progress * .pi)
        return ProjectionTransform(CGAffineTransform(
            translationX: from.x + (to.x - from.x) * progress + bend * lift,
            y: from.y + (to.y - from.y) * progress - 40 * lift))
    }
}

/// The player's gold: rolls to its new value, and coins fly here.
public struct Purse: View {
    let gold: Int64
    @Environment(Juice.self) private var juice: Juice?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(_ gold: Int64) {
        self.gold = gold
    }

    public var body: some View {
        GoldLabel(gold)
            .phaseAnimator([1.0, 1.18, 1.0], trigger: juice?.landed ?? 0) { view, scale in
                view.scaleEffect(reduceMotion ? 1 : scale)
            } animation: { _ in .easeOut(duration: 0.12) }
            .onGeometryChange(for: CGPoint.self) { g in
                let f = g.frame(in: .global)
                return CGPoint(x: f.minX + 12, y: f.midY)
            } action: { juice?.purse = $0 }
    }
}

/// Remembers where a view is, so an effect can start from it.
extension View {
    public func tracksCenter(_ point: Binding<CGPoint>) -> some View {
        onGeometryChange(for: CGPoint.self) { g in
            let f = g.frame(in: .global)
            return CGPoint(x: f.midX, y: f.midY)
        } action: { point.wrappedValue = $0 }
    }
}

/// "+3" with the item's icon, one line per item, rising off whatever it is attached to each
/// time `trigger` changes.
public struct ItemPops: ViewModifier {
    /// More lines than this would hide the screen; the biggest come first.
    static let limit = 3

    let gains: [(key: String, qty: Int64)]
    let trigger: Int
    @State private var shown: [(key: String, qty: Int64)] = []
    @State private var up = false
    /// Which pop is showing, so an earlier one's end can't hide it.
    @State private var current = 0
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public func body(content: Content) -> some View {
        content
            .scaleEffect(!shown.isEmpty && !up && !reduceMotion ? 1.15 : 1)
            .overlay(alignment: .bottom) {
                if !shown.isEmpty {
                    VStack(alignment: .leading, spacing: 0) {
                        ForEach(shown, id: \.key) { g in
                            HStack(spacing: 4) {
                                Text(verbatim: "+\(Format.number(g.qty, compact: true))")
                                    .font(.digits(.callout))
                                    .foregroundStyle(Palette.energy)
                                    .shadow(color: Palette.outline, radius: 0, x: 1.5, y: 1.5)
                                PixelIcon(key: g.key, size: 20)
                            }
                        }
                    }
                    .fixedSize()
                    .offset(y: reduceMotion ? 0 : (up ? -44 : -8))
                    .opacity(up ? 0 : 1)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
                }
            }
            .onChange(of: trigger) { _, new in
                guard !gains.isEmpty else { return }
                current = new
                shown = Array(gains.prefix(Self.limit))
                up = false
                withAnimation(.easeOut(duration: 0.15)) {} completion: {
                    guard current == new else { return }
                    withAnimation(.easeIn(duration: 1.3)) { up = true } completion: {
                        if current == new { shown = [] }
                    }
                }
            }
    }
}

extension View {
    public func itemPops(_ gains: [(key: String, qty: Int64)], trigger: Int) -> some View {
        modifier(ItemPops(gains: gains, trigger: trigger))
    }

    /// Sparks off the view each time `trigger` changes (a hammer strike, an upgrade).
    public func sparks(trigger: Int, count: Int = 14) -> some View {
        overlay { SparkBurst(trigger: trigger, count: count) }
    }
}

struct SparkBurst: View {
    let trigger: Int
    let count: Int
    @State private var start: Date?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        ZStack {
            if let start {
                TimelineView(.animation) { ctx in
                    Canvas { g, size in
                        let t = ctx.date.timeIntervalSince(start)
                        for i in 0..<count {
                            let angle = -Double.pi * (0.1 + 0.8 * Noise.unit(i, 3))
                            let speed = 90 + 130 * Noise.unit(i, 4)
                            let x = size.width / 2 + cos(angle) * speed * t
                            let y = size.height / 2 + sin(angle) * speed * t + 260 * t * t
                            let s: CGFloat = i.isMultiple(of: 3) ? 5 : 3
                            g.fill(
                                Path(CGRect(x: x, y: y, width: s, height: s)),
                                with: .color((i.isMultiple(of: 2) ? Palette.energy : Palette.accent).opacity(max(1 - t / 0.7, 0))))
                        }
                    }
                }
                // Sparks travel past the view's edges.
                .frame(width: 260, height: 220)
            }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
        .onChange(of: trigger) { _, _ in
            guard !reduceMotion else { return }
            start = Date()
        }
        .task(id: start) {
            guard start != nil else { return }
            try? await Task.sleep(for: .milliseconds(700))
            guard !Task.isCancelled else { return }
            start = nil
        }
    }
}

/// A big moment: the plaque that drops in from the top (level up, quest ready, achievement).
public struct PlaqueView: View {
    let title: String
    let detail: String
    let icon: String?
    @State private var landed = 0
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(title: String, detail: String, icon: String?) {
        self.title = title
        self.detail = detail
        self.icon = icon
    }

    public var body: some View {
        HStack(spacing: 14) {
            Group {
                if let icon {
                    PixelIcon(key: icon, size: 48)
                } else {
                    GlyphIcon(.quest, size: 44)
                }
            }
            .padding(6)
            .plate(.well)
            .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: title)
                    .font(Typography.display(21, relativeTo: .title3))
                    .foregroundStyle(Palette.accentLight)
                Text(verbatim: detail).font(.game(.callout))
            }
            .foregroundStyle(Palette.textPrimary)
        }
        .panel(.lit, padding: 12)
        .sparks(trigger: landed, count: 22)
        .padding(.horizontal, 12)
        .frame(maxWidth: 560)
        .accessibilityElement(children: .combine)
        .task {
            try? await Task.sleep(for: .milliseconds(200))
            landed += 1
            AccessibilityNotification.Announcement("\(title). \(detail)").post()
        }
    }
}

/// Rocks a working tool back and forth in hard steps, like a two-frame sprite.
public struct Working: ViewModifier {
    let active: Bool
    @State private var running = false

    public func body(content: Content) -> some View {
        TimelineView(.animation(minimumInterval: 0.18, paused: !(active && running))) { ctx in
            let frame = Int(ctx.date.timeIntervalSinceReferenceDate / 0.18) % 4
            let angle = active && running ? [-14.0, -4, 12, 2][frame] : 0
            content.rotationEffect(.degrees(angle), anchor: .bottomLeading)
        }
        .decorativeLoop($running)
    }
}

extension View {
    public func working(_ active: Bool) -> some View { modifier(Working(active: active)) }
}
