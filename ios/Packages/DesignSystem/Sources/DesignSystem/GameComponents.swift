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

/// A stable hue per category key (DESIGN_UI §2 `category.<key>`): content can add
/// categories without code changes.
public enum CategoryColor {
    public static func color(for key: String) -> Color {
        var h: UInt64 = 1469598103934665603
        for b in key.utf8 {
            h = (h ^ UInt64(b)) &* 1099511628211
        }
        return Color(hue: Double(h % 360) / 360, saturation: 0.55, brightness: 0.75)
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

/// Gold with its coin symbol.
public struct GoldLabel: View {
    let amount: Int64
    let compact: Bool

    public init(_ amount: Int64, compact: Bool = false) {
        self.amount = amount
        self.compact = compact
    }

    public var body: some View {
        Label {
            Text(verbatim: Format.number(amount, compact: compact)).monospacedDigit()
        } icon: {
            Image(systemName: "circle.circle.fill").foregroundStyle(Palette.energy)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("\(Format.number(amount)) gold", bundle: .module))
    }
}

/// An item's icon with its quantity badge.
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
            .padding(4)
            .background(Palette.surfaceRaised, in: .rect(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).stroke(Palette.textSecondary.opacity(0.2)))
            .overlay(alignment: .bottomTrailing) {
                if let qty {
                    Text(verbatim: Format.number(qty, compact: true))
                        .font(.caption2.weight(.bold)).monospacedDigit()
                        .padding(.horizontal, 4)
                        .background(.thinMaterial, in: .capsule)
                        .offset(x: 4, y: 4)
                }
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(Text(verbatim: icons.label(for: key)))
            .accessibilityValue(qty.map { Text(verbatim: Format.number($0)) } ?? Text(verbatim: ""))
    }
}

/// A plain progress bar.
public struct ProgressBar: View {
    let value: Double
    let tint: Color

    public init(value: Double, tint: Color = Palette.accent) {
        self.value = value
        self.tint = tint
    }

    public var body: some View {
        GeometryReader { g in
            ZStack(alignment: .leading) {
                Capsule().fill(Palette.textSecondary.opacity(0.18))
                Capsule().fill(tint).frame(width: g.size.width * min(max(value, 0), 1))
            }
        }
        .frame(height: 8)
        .accessibilityElement()
        .accessibilityValue(Text(verbatim: Format.percent(min(max(value, 0), 1))))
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
        TimelineView(.periodic(from: .now, by: 0.25)) { ctx in
            let now = ctx.date.addingTimeInterval(skew)
            let total = max(end.timeIntervalSince(start), 0.001)
            let value = now.timeIntervalSince(start) / total
            let remaining = end.timeIntervalSince(now)
            HStack(spacing: 8) {
                ProgressBar(value: value, tint: tint)
                if showsRemaining {
                    Text(verbatim: Format.duration(remaining))
                        .font(.caption.monospacedDigit())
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
                Text("Level \(level)", bundle: .module).font(.subheadline.weight(.semibold))
                Spacer(minLength: 0)
                Group {
                    if let next {
                        Text(verbatim: "\(Format.number(xp, compact: true)) / \(Format.number(next, compact: true)) XP")
                    } else {
                        Text("Max level", bundle: .module)
                    }
                }
                .font(.caption.monospacedDigit())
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
        let icon = Image(systemName: "bolt.fill").foregroundStyle(Palette.energy)
        let value = Text(verbatim: "\(energy)/\(max)").font(.caption.monospacedDigit()).fixedSize()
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

    public init(label: String, value: String, delta: String? = nil) {
        self.label = label
        self.value = value
        self.delta = delta
    }

    public var body: some View {
        AdaptiveStack {
            Text(verbatim: label)
            Spacer(minLength: 0)
            Text(verbatim: value).monospacedDigit().fontWeight(.semibold)
            if let delta {
                Text(verbatim: delta).font(.caption).foregroundStyle(Palette.success)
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
                        PixelIcon(key: l.key, size: 24)
                        Text(verbatim: icons.label(for: l.key)).font(.callout)
                    }
                    Spacer(minLength: 0)
                    Text(verbatim: "\(Format.number(l.have, compact: true)) / \(Format.number(l.need))")
                        .font(.callout.monospacedDigit())
                        .foregroundStyle(l.have >= l.need ? Palette.success : Palette.danger)
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(Text(verbatim: icons.label(for: l.key)))
                .accessibilityValue(Text("\(Format.number(l.have)) of \(Format.number(l.need))", bundle: .module))
            }
            if let gold, gold.need > 0 {
                HStack {
                    GoldLabel(gold.need)
                    Spacer()
                    Text(verbatim: Format.number(gold.have, compact: true))
                        .font(.callout.monospacedDigit())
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
                Text(verbatim: text).font(.callout).foregroundStyle(Palette.textSecondary)
            }
            ForEach(goals) { g in
                VStack(alignment: .leading, spacing: 2) {
                    AdaptiveStack {
                        Text(verbatim: g.label).font(.caption)
                        Spacer(minLength: 0)
                        Text(verbatim: "\(Format.number(min(g.current, g.target), compact: true))/\(Format.number(g.target, compact: true))")
                            .font(.caption.monospacedDigit())
                    }
                    ProgressBar(value: g.target > 0 ? Double(g.current) / Double(g.target) : 1, tint: Palette.success)
                }
                .accessibilityElement(children: .combine)
            }
            if ready, let onClaim {
                PrimaryButton("Claim reward", isLoading: isClaiming, action: onClaim)
                    .accessibilityIdentifier("quest.claim")
            }
        }
        .padding()
        .background(Palette.surfaceRaised, in: .rect(cornerRadius: 16))
    }
}

/// Empty lists (DESIGN_UI §5).
public struct EmptyState: View {
    let title: LocalizedStringKey
    let systemImage: String
    let message: LocalizedStringKey?

    public init(_ title: LocalizedStringKey, systemImage: String, message: LocalizedStringKey? = nil) {
        self.title = title
        self.systemImage = systemImage
        self.message = message
    }

    public var body: some View {
        ContentUnavailableView {
            Label(title, systemImage: systemImage)
        } description: {
            if let message { Text(message) }
        }
    }
}

/// Skeleton rows while a list loads (DESIGN_UI §5).
public struct LoadingRows: View {
    let count: Int

    public init(count: Int = 5) {
        self.count = count
    }

    public var body: some View {
        ForEach(0..<count, id: \.self) { _ in
            HStack(spacing: 12) {
                RoundedRectangle(cornerRadius: 8).frame(width: 40, height: 40)
                VStack(alignment: .leading, spacing: 6) {
                    RoundedRectangle(cornerRadius: 4).frame(width: 140, height: 12)
                    RoundedRectangle(cornerRadius: 4).frame(width: 90, height: 10)
                }
            }
            .foregroundStyle(Palette.textSecondary.opacity(0.15))
            .redacted(reason: .placeholder)
            .accessibilityHidden(true)
        }
    }
}

/// A short-lived notice at the top of the screen (level up, quest ready).
public struct ToastView: View {
    let text: String
    let highlight: Bool

    public init(_ text: String, highlight: Bool = false) {
        self.text = text
        self.highlight = highlight
    }

    public var body: some View {
        Text(verbatim: text)
            .font(.callout.weight(.semibold))
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            .glassEffect(highlight ? .regular.tint(Palette.accent.opacity(0.35)) : .regular, in: .capsule)
            .accessibilityAddTraits(.isStaticText)
    }
}
