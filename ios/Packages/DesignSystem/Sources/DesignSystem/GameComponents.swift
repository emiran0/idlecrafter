import SwiftUI

// Shared game widgets (DESIGN_UI §5). They take plain values: no game rules, no content
// lookups. Strings shown here come from callers or from this package's catalog.

/// Locale-aware number, duration and gold formatting (DESIGN_UI §6).
public enum Format {
    /// 1,234 → "1,234"; with `compact`, 1,234,567 → "1.2M".
    public static func number(_ n: Int64, compact: Bool = false) -> String {
        compact && abs(n) >= 10_000
            ? n.formatted(.number.notation(.compactName).precision(.fractionLength(0...1)))
            : n.formatted(.number)
    }

    /// 75 → "1:15"; 3,725 → "1:02:05".
    public static func duration(_ seconds: TimeInterval) -> String {
        let s = max(Int(seconds.rounded(.up)), 0)
        let (h, m, sec) = (s / 3600, s / 60 % 60, s % 60)
        return h > 0
            ? String(format: "%d:%02d:%02d", h, m, sec)
            : String(format: "%d:%02d", m, sec)
    }

    /// Time left on a running timer, to the nearest second: it opens on the full length and
    /// ends on 0:00, each for half a second (D60).
    public static func countdown(_ seconds: TimeInterval) -> String {
        duration(seconds - countdownShift)
    }

    /// Ending a text that rounds up this much early makes it round to the nearest second.
    public static let countdownShift: TimeInterval = 0.5

    /// Long, spoken form for VoiceOver ("1 minute, 15 seconds").
    public static func spokenDuration(_ seconds: TimeInterval) -> String {
        Duration.seconds(max(seconds.rounded(.up), 0)).formatted(.units(allowed: [.hours, .minutes, .seconds], width: .wide))
    }

    public static func percent(_ value: Double) -> String {
        value.formatted(.percent.precision(.fractionLength(0...1)))
    }

    public static func stat(_ value: Double) -> String {
        value.formatted(.number.precision(.fractionLength(0...2)))
    }
}

/// A stable, muted colour per category key (DESIGN_UI §2): content can add categories without
/// code changes. Dyes that sit on dark wood; light enough for text and bars.
public enum CategoryColor {
    private static let dyes: [UInt32] = [
        0xC9A06A, 0x9DB56B, 0x7FB0A6, 0x8FA9C9, 0xB79AC2, 0xD08C7A, 0xD6B45E, 0xA8A59B,
    ]

    public static func color(for key: String) -> Color {
        var h: UInt64 = 1469598103934665603
        for b in key.utf8 {
            h = (h ^ UInt64(b)) &* 1099511628211
        }
        return Color(rgb: dyes[Int(h % UInt64(dyes.count))])
    }
}

/// A row that becomes a column at accessibility text sizes (DESIGN_UI §6), so numbers never
/// wrap mid-value.
public struct AdaptiveStack<Content: View>: View {
    let spacing: CGFloat?
    let content: Content
    @Environment(\.dynamicTypeSize) private var size

    public init(spacing: CGFloat? = nil, @ViewBuilder content: () -> Content) {
        self.spacing = spacing
        self.content = content()
    }

    public var body: some View {
        if size.isAccessibilitySize {
            VStack(alignment: .leading, spacing: spacing) { content }
        } else {
            HStack(spacing: spacing) { content }
        }
    }
}

/// Gold with its coin.
public struct GoldLabel: View {
    let amount: Int64
    let compact: Bool

    public init(_ amount: Int64, compact: Bool = false) {
        self.amount = amount
        self.compact = compact
    }

    public var body: some View {
        HStack(spacing: 6) {
            GlyphIcon(.coin, size: 18)
            Text(verbatim: Format.number(amount, compact: compact))
                .font(.digits(.body))
                .foregroundStyle(Palette.energy)
                .contentTransition(.numericText(value: Double(amount)))
                .animation(.easeOut(duration: 0.5), value: amount)
        }
        .fixedSize()
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("\(Format.number(amount)) gold", bundle: .module))
    }
}

/// An item in its slot, with its quantity.
public struct ItemTile: View {
    let key: String
    let qty: Int64?
    let size: CGFloat
    @Environment(\.iconProvider) private var icons

    public init(key: String, qty: Int64? = nil, size: CGFloat = 48) {
        self.key = key
        self.qty = qty
        self.size = size
    }

    public var body: some View {
        PixelIcon(key: key, size: size)
            .padding(6)
            .plate(.well)
            .overlay(alignment: .bottomTrailing) {
                if let qty {
                    Text(verbatim: Format.number(qty, compact: true))
                        .font(.digits(.caption2))
                        .foregroundStyle(Palette.textPrimary)
                        .padding(.horizontal, 4)
                        .background(Palette.outline.opacity(0.85))
                        .padding(3)
                }
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(Text(verbatim: icons.label(for: key)))
            .accessibilityValue(qty.map { Text(verbatim: Format.number($0)) } ?? Text(verbatim: ""))
    }
}

/// A progress bar of blocks in a sunken track.
public struct ProgressBar: View {
    let value: Double
    let tint: Color
    let height: CGFloat

    public init(value: Double, tint: Color = Palette.accent, height: CGFloat = 14) {
        self.value = value
        self.tint = tint
        self.height = height
    }

    public var body: some View {
        let v = min(max(value, 0), 1)
        Canvas { g, size in
            // Track, then the lit part with a highlight and a tick every few pixels.
            let track = CGRect(origin: .zero, size: size)
            g.fill(NotchedRect(step: 1.5).path(in: track), with: .color(Palette.outline))
            let inner = track.insetBy(dx: 2, dy: 2)
            g.fill(Path(inner), with: .color(Palette.well))
            let lit = CGRect(x: inner.minX, y: inner.minY, width: inner.width * v, height: inner.height)
            g.fill(Path(lit), with: .color(tint))
            g.fill(Path(CGRect(x: lit.minX, y: lit.minY, width: lit.width, height: 2)), with: .color(.white.opacity(0.35)))
            g.fill(Path(CGRect(x: lit.minX, y: lit.maxY - 2, width: lit.width, height: 2)), with: .color(.black.opacity(0.25)))
            var x = inner.minX + 10
            while x < inner.maxX {
                g.fill(Path(CGRect(x: x, y: inner.minY, width: 2, height: inner.height)), with: .color(Palette.outline.opacity(0.45)))
                x += 12
            }
        }
        .frame(height: height)
        .accessibilityElement()
        .accessibilityValue(Text(verbatim: Format.percent(v)))
    }
}

/// Redraws a `TimelineView` only when a timer turns over: at `next`, then every `length` seconds
/// up to `end`. Far cheaper than redrawing on a fixed beat (D60). Dates are device time.
public struct TurnoverSchedule: TimelineSchedule {
    let next: Date
    let length: TimeInterval?
    let end: Date
    /// Just past the turnover, so rounding never shows the old value once more.
    static let nudge: TimeInterval = 0.02

    /// `length`: seconds between turnovers; without it `next` is the only one.
    public init(next: Date, every length: TimeInterval? = nil, until end: Date = .distantFuture) {
        self.next = next
        self.length = length.flatMap { $0 > 0 ? $0 : nil }
        self.end = end
    }

    public func entries(from startDate: Date, mode: TimelineScheduleMode) -> AnyIterator<Date> {
        var first = true
        var due: Date? = next
        // Turnovers that already passed are covered by the first entry.
        if next <= startDate {
            due = length.map { l in
                next.addingTimeInterval(((startDate.timeIntervalSince(next) / l).rounded(.down) + 1) * l)
            }
        }
        return AnyIterator {
            if first {
                first = false
                return startDate
            }
            guard let d = due, d <= end else { return nil }
            due = length.map { d.addingTimeInterval($0) }
            return d.addingTimeInterval(Self.nudge)
        }
    }
}

/// Progress from `start` to `end` on the server's clock, redrawn locally with `TimelineView`
/// (no polling, IOS §5). `skew` is server minus device time.
public struct TimedProgressBar: View {
    let start: Date
    let end: Date
    let skew: TimeInterval
    let tint: Color
    let showsRemaining: Bool

    public init(start: Date, end: Date, skew: TimeInterval = 0, tint: Color = Palette.accent, showsRemaining: Bool = true) {
        self.start = start
        self.end = end
        self.skew = skew
        self.tint = tint
        self.showsRemaining = showsRemaining
    }

    public var body: some View {
        // In step with `end`, so the text changes on time.
        TimelineView(.periodic(from: start.addingTimeInterval(TurnoverSchedule.nudge - skew), by: 0.25)) { ctx in
            let now = ctx.date.addingTimeInterval(skew)
            let total = max(end.timeIntervalSince(start), 0.001)
            let value = now.timeIntervalSince(start) / total
            let remaining = end.timeIntervalSince(now)
            HStack(spacing: 8) {
                ProgressBar(value: value, tint: tint)
                if showsRemaining {
                    Text(verbatim: Format.countdown(remaining))
                        .font(.digits(.caption))
                        .foregroundStyle(Palette.textSecondary)
                        .frame(minWidth: 40, alignment: .trailing)
                }
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(Text("Progress", bundle: .module))
            .accessibilityValue(Text(verbatim: Format.spokenDuration(remaining)))
        }
    }
}

/// "Batch done in 16:20": a quiet line under a craft, ticking by itself like the other
/// countdowns (`Format.countdown`). `end` is server time, `skew` server minus device time.
public struct TimeLeftLine: View {
    let label: Text
    let end: Date
    let skew: TimeInterval

    public init(_ label: Text, end: Date, skew: TimeInterval) {
        self.label = label
        self.end = end
        self.skew = skew
    }

    public var body: some View {
        let now = Date()
        let local = end.addingTimeInterval(-skew - Format.countdownShift)
        HStack(spacing: 8) {
            label.font(.game(.caption))
            Spacer(minLength: 0)
            Text(timerInterval: now...max(local, now), countsDown: true)
                .font(.digits(.caption))
                .multilineTextAlignment(.trailing)
        }
        .foregroundStyle(Palette.textSecondary)
        .accessibilityElement(children: .combine)
    }
}

/// Time left until a server timestamp, as a ticking countdown in its own slot so it stands out
/// in a row. The system ticks the text by itself; it reaches 0:00 half a second early
/// (`Format.countdown`) and stays there until its owner redraws (D60).
public struct CountdownPlate: View {
    let label: Text
    let end: Date
    let skew: TimeInterval
    let glyph: Glyph

    public init(_ label: Text, end: Date, skew: TimeInterval, glyph: Glyph) {
        self.label = label
        self.end = end
        self.skew = skew
        self.glyph = glyph
    }

    public var body: some View {
        // Server time → this device's clock.
        let local = end.addingTimeInterval(-skew - Format.countdownShift)
        HStack(spacing: 10) {
            GlyphIcon(glyph, size: 20)
            label.font(.game(.callout))
            Spacer(minLength: 8)
            Text(timerInterval: Date()...max(local, Date()), countsDown: true)
                .font(.digits(.title3))
                .multilineTextAlignment(.trailing)
        }
        .foregroundStyle(Palette.accent)
        .panel(.well, padding: 9)
        .accessibilityElement(children: .combine)
    }
}

/// A category's level and its XP bar.
public struct XPBar: View {
    let level: Int
    let progress: Double
    let xp: Int64
    let next: Int64?
    let tint: Color

    public init(level: Int, progress: Double, xp: Int64, next: Int64?, tint: Color = Palette.accent) {
        self.level = level
        self.progress = progress
        self.xp = xp
        self.next = next
        self.tint = tint
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            AdaptiveStack {
                Text("Level \(level)", bundle: .module).font(Typography.display(15, relativeTo: .subheadline))
                Spacer(minLength: 0)
                Group {
                    if let next {
                        Text(verbatim: "\(Format.number(xp, compact: true)) / \(Format.number(next, compact: true)) XP")
                    } else {
                        Text("Max level", bundle: .module)
                    }
                }
                .font(.digits(.caption))
                .foregroundStyle(Palette.textSecondary)
            }
            ProgressBar(value: progress, tint: tint)
        }
        .accessibilityElement(children: .combine)
    }
}

/// The energy bar (DESIGN_UI §2 `energy`). Turns to `danger` when low. At accessibility text
/// sizes the value sits above the bar.
public struct EnergyBar: View {
    let energy: Int
    let max: Int
    @Environment(\.dynamicTypeSize) private var size

    public init(energy: Int, max: Int) {
        self.energy = energy
        self.max = max
    }

    public var body: some View {
        let ratio = max > 0 ? Double(energy) / Double(max) : 0
        let icon = GlyphIcon(.energy, size: 18)
        let value = Text(verbatim: "\(energy)/\(max)").font(.digits(.caption)).fixedSize()
        let bar = ProgressBar(value: ratio, tint: ratio < 0.15 ? Palette.danger : Palette.energy)
        Group {
            if size.isAccessibilitySize {
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 6) { icon; value }
                    bar
                }
            } else {
                HStack(spacing: 8) { icon; bar; value }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Energy", bundle: .module))
        .accessibilityValue(Text(verbatim: "\(energy) / \(max)"))
    }
}

/// "Attack 12.5".
public struct StatRow: View {
    let label: String
    let value: String
    let delta: String?
    /// For addresses and other text that must be read letter by letter.
    let plain: Bool

    public init(label: String, value: String, delta: String? = nil, plain: Bool = false) {
        self.label = label
        self.value = value
        self.delta = delta
        self.plain = plain
    }

    public var body: some View {
        AdaptiveStack {
            Text(verbatim: label).foregroundStyle(Palette.textSecondary)
            Spacer(minLength: 0)
            Text(verbatim: value).font(plain ? .game(.callout) : .digits(.callout))
            if let delta {
                Text(verbatim: delta).font(.digits(.caption)).foregroundStyle(Palette.success)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

/// Inputs with have/need colouring (DESIGN_UI §5).
public struct CostView: View {
    public struct Line: Identifiable, Sendable {
        public let key: String
        public let need: Int64
        public let have: Int64
        public var id: String { key }
        public init(key: String, need: Int64, have: Int64) {
            self.key = key
            self.need = need
            self.have = have
        }
    }

    let lines: [Line]
    let gold: (need: Int64, have: Int64)?
    @Environment(\.iconProvider) private var icons

    public init(_ lines: [Line], gold: (need: Int64, have: Int64)? = nil) {
        self.lines = lines
        self.gold = gold
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(lines) { l in
                AdaptiveStack(spacing: 8) {
                    HStack(spacing: 8) {
                        PixelIcon(key: l.key, size: 28)
                        Text(verbatim: icons.label(for: l.key)).font(.game(.callout))
                    }
                    Spacer(minLength: 0)
                    Text(verbatim: "\(Format.number(l.have, compact: true)) / \(Format.number(l.need))")
                        .font(.digits(.callout))
                        .foregroundStyle(l.have >= l.need ? Palette.success : Palette.danger)
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(Text(verbatim: icons.label(for: l.key)))
                .accessibilityValue(Text("\(Format.number(l.have)) of \(Format.number(l.need))", bundle: .module))
            }
            if let gold, gold.need > 0 {
                HStack {
                    GoldLabel(gold.need)
                    Spacer(minLength: 0)
                    Text(verbatim: Format.number(gold.have, compact: true))
                        .font(.digits(.callout))
                        .foregroundStyle(gold.have >= gold.need ? Palette.success : Palette.danger)
                }
            }
        }
    }
}

/// A quest with its goals and, once ready, the claim button.
public struct QuestCard: View {
    public struct Goal: Identifiable, Sendable {
        public let id: Int
        public let label: String
        public let current: Int64
        public let target: Int64
        public init(id: Int, label: String, current: Int64, target: Int64) {
            self.id = id
            self.label = label
            self.current = current
            self.target = target
        }
    }

    let title: String
    let text: String
    let goals: [Goal]
    let ready: Bool
    let isClaiming: Bool
    let onClaim: (() -> Void)?

    public init(title: String, text: String, goals: [Goal], ready: Bool, isClaiming: Bool = false, onClaim: (() -> Void)?) {
        self.title = title
        self.text = text
        self.goals = goals
        self.ready = ready
        self.isClaiming = isClaiming
        self.onClaim = onClaim
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(verbatim: title).font(Typography.display(17, relativeTo: .headline))
            if !text.isEmpty {
                Text(verbatim: text).font(.game(.callout)).foregroundStyle(Palette.textSecondary)
            }
            ForEach(goals) { g in
                VStack(alignment: .leading, spacing: 2) {
                    AdaptiveStack {
                        Text(verbatim: g.label).font(.game(.caption))
                        Spacer(minLength: 0)
                        Text(verbatim: "\(Format.number(min(g.current, g.target), compact: true))/\(Format.number(g.target, compact: true))")
                            .font(.digits(.caption))
                    }
                    ProgressBar(value: g.target > 0 ? Double(g.current) / Double(g.target) : 1, tint: Palette.success)
                }
                .accessibilityElement(children: .combine)
            }
            if ready, let onClaim {
                PrimaryButton("Claim reward", glyph: .coin, isLoading: isClaiming, action: onClaim)
                    .accessibilityIdentifier("quest.claim")
            }
        }
        .panel(ready ? .lit : .wood)
    }
}

/// Empty lists (DESIGN_UI §5).
public struct EmptyState: View {
    let title: LocalizedStringKey
    let glyph: Glyph
    let message: LocalizedStringKey?

    public init(_ title: LocalizedStringKey, glyph: Glyph, message: LocalizedStringKey? = nil) {
        self.title = title
        self.glyph = glyph
        self.message = message
    }

    public var body: some View {
        VStack(spacing: 10) {
            GlyphIcon(glyph, size: 48).opacity(0.8)
            Text(title).font(Typography.display(18, relativeTo: .headline))
            if let message {
                Text(message).font(.game(.callout)).foregroundStyle(Palette.textSecondary)
            }
        }
        .multilineTextAlignment(.center)
        .padding(.vertical, 20)
        .frame(maxWidth: .infinity)
        .panel(.well)
        .accessibilityElement(children: .combine)
    }
}

/// Empty shelves while a list loads (DESIGN_UI §5).
public struct LoadingRows: View {
    let count: Int

    public init(count: Int = 5) {
        self.count = count
    }

    public var body: some View {
        VStack(spacing: 10) {
            ForEach(0..<count, id: \.self) { i in
                HStack(spacing: 12) {
                    Color.clear.frame(width: 40, height: 40).plate(.well)
                    VStack(alignment: .leading, spacing: 8) {
                        Rectangle().frame(width: 120 + CGFloat(i % 3) * 24, height: 10)
                        Rectangle().frame(width: 84, height: 8)
                    }
                    .foregroundStyle(Palette.woodLight.opacity(0.5))
                }
                .panel(padding: 10)
            }
        }
        .accessibilityHidden(true)
    }
}
