import APIClient
import DesignSystem
import GameContent
import SwiftUI

/// What a producer is doing, as far as the latest state tells. Display only: the server
/// settles production by its own rules (GAME_DESIGN §3).
public enum ProducerStatus: Equatable, Sendable {
    case beingCrafted
    case off
    case working
    /// Switched on, but there is too little of this item for a roll.
    case missing(String)
    /// Switched on, but everything it makes is at its storage limit.
    case full
}

/// All the pieces of one kind of producer the player owns ("Drill ×3"), oldest first.
public struct ProducerGroup: Identifiable, Equatable, Sendable {
    public let key: String
    public let pieces: [InstanceView]
    public var id: String { key }

    public init(key: String, pieces: [InstanceView]) {
        self.key = key
        self.pieces = pieces
    }

    public var ids: Set<Int64> { Set(pieces.map(\.id)) }

    /// The pieces that can be switched on or off now.
    public func ready(at now: Date) -> [InstanceView] { pieces.filter { $0.readyAt <= now } }

    /// When the next piece still being crafted is done.
    public func nextReady(after now: Date) -> Date? { pieces.map(\.readyAt).filter { $0 > now }.min() }
}

@MainActor
public enum Producers {
    /// The player's producers, grouped by kind; only one skill's when `category` is given. A
    /// producer without a category of its own (`core.*`) belongs to its first product's.
    public static func groups(_ snapshot: PlayerSnapshot, content: ContentStore, category: String? = nil) -> [ProducerGroup] {
        let pieces = snapshot.instances.filter { i in
            content.producer(equipment: i.key, tier: Int(i.tier)) != nil
                && (category == nil || content.skillOf(equipment: i.key, tier: Int(i.tier)) == category)
        }
        return Dictionary(grouping: pieces, by: \.key)
            .map { ProducerGroup(key: $0.key, pieces: $0.value.sorted { $0.id < $1.id }) }
            .sorted { $0.key < $1.key }
    }

    public static func status(
        _ piece: InstanceView, snapshot: PlayerSnapshot, content: ContentStore, now: Date
    ) -> ProducerStatus {
        if piece.readyAt > now { return .beingCrafted }
        guard piece.enabled else { return .off }
        guard let def = content.producer(equipment: piece.key, tier: Int(piece.tier)), !def.outputs.isEmpty else { return .working }
        let open = def.outputs.filter { o in def.storageCap.map { snapshot.qty(o.item) < $0 } ?? true }
        if open.isEmpty { return .full }
        return def.inputs.entries.first { snapshot.qty($0.key) < $0.qty }.map { .missing($0.key) } ?? .working
    }

    /// What some pieces do together every so many seconds.
    public struct Cycle: Equatable, Sendable, Identifiable {
        public struct Amount: Equatable, Sendable, Identifiable {
            public let item: String
            public let qty: Int64
            public var id: String { item }

            public init(item: String, qty: Int64) {
                self.item = item
                self.qty = qty
            }
        }

        public let seconds: Int64
        public let uses: [Amount]
        /// Made every time; lucky finds aren't told here.
        public let makes: [Amount]
        public var id: Int64 { seconds }
    }

    /// The cycles of the pieces switched on, or of all while none is. Pieces of different speeds
    /// are told apart, the quickest first.
    public static func cycles(_ pieces: [InstanceView], content: ContentStore) -> [Cycle] {
        let on = pieces.filter(\.enabled)
        var bySpeed: [Int64: [ProducerDef]] = [:]
        for piece in on.isEmpty ? pieces : on {
            guard let def = content.producer(equipment: piece.key, tier: Int(piece.tier)) else { continue }
            // The server's speed counts boosts; it is sent while the piece is on.
            bySpeed[piece.tickSeconds ?? def.tickSeconds, default: []].append(def)
        }
        return bySpeed.sorted { $0.key < $1.key }.map { cycle($0.value, seconds: $0.key) }
    }

    public static func cycle(_ defs: [ProducerDef], seconds: Int64) -> Cycle {
        func sum(_ amounts: [(String, Int64)]) -> [Cycle.Amount] {
            Dictionary(amounts, uniquingKeysWith: +).sorted { $0.key < $1.key }.map { .init(item: $0.key, qty: $0.value) }
        }
        let sure = defs.flatMap(\.outputs).filter { $0.chance >= 1 }
        return Cycle(
            seconds: seconds,
            uses: sum(defs.flatMap { $0.inputs.entries.map { ($0.key, $0.qty) } }),
            makes: sum(sure.map { ($0.item, $0.qty) }))
    }

    /// What all the player's running producers make and use of an item per minute
    /// (server-computed, D44), whatever their speeds. `nil` while none of them uses it.
    public static func balance(_ item: String, snapshot: PlayerSnapshot) -> (makes: Double, uses: Double)? {
        let on = snapshot.instances.filter(\.enabled)
        let uses = on.compactMap { $0.usesPerMinute?.additionalProperties[item] }.reduce(0, +)
        let makes = on.compactMap { $0.makesPerMinute?.additionalProperties[item] }.reduce(0, +)
        return uses > 0 ? (makes, uses) : nil
    }
}

/// Content that depends on whether something has finished being crafted, redrawn at that moment.
public struct WhenReady<Content: View>: View {
    let readyAt: Date?
    let snapshot: PlayerSnapshot
    let content: (Bool) -> Content

    public init(_ readyAt: Date?, snapshot: PlayerSnapshot, @ViewBuilder content: @escaping (Bool) -> Content) {
        self.readyAt = readyAt
        self.snapshot = snapshot
        self.content = content
    }

    public var body: some View {
        if let readyAt, readyAt > snapshot.serverNow() {
            TimelineView(TurnoverSchedule(next: readyAt.addingTimeInterval(-snapshot.clockSkew))) { ctx in
                content(readyAt <= snapshot.serverNow(ctx.date))
            }
        } else {
            content(true)
        }
    }
}

/// "Being crafted", counting down; nothing once it is done.
public struct CraftCountdown: View {
    let readyAt: Date
    let snapshot: PlayerSnapshot

    public init(_ readyAt: Date, snapshot: PlayerSnapshot) {
        self.readyAt = readyAt
        self.snapshot = snapshot
    }

    public var body: some View {
        WhenReady(readyAt, snapshot: snapshot) { ready in
            if !ready {
                CountdownPlate(Text("Being crafted"), end: readyAt, skew: snapshot.clockSkew, glyph: .hammer)
            }
        }
    }
}

/// Where combat gear stands: worn, ready to wear, or still being crafted.
public struct GearState: View {
    let piece: InstanceView
    let snapshot: PlayerSnapshot

    public init(_ piece: InstanceView, snapshot: PlayerSnapshot) {
        self.piece = piece
        self.snapshot = snapshot
    }

    public var body: some View {
        WhenReady(piece.readyAt, snapshot: snapshot) { ready in
            Group {
                if !ready {
                    Text("Being crafted").foregroundStyle(Palette.accent)
                } else if snapshot.slot(of: piece.id) != nil {
                    Text("Equipped").foregroundStyle(Palette.success)
                } else {
                    Text("Not equipped").foregroundStyle(Palette.textSecondary)
                }
            }
            .font(.game(.caption))
        }
    }
}

/// "+2" with the item's icon, rising silently off a producer when a sync brings what it made.
private struct ProducerPops: ViewModifier {
    let pieces: Set<Int64>
    @Environment(GameStore.self) private var store

    func body(content: Content) -> some View {
        content.itemPops(store.production.gained(by: pieces), trigger: store.production.id)
    }
}

extension View {
    public func producerPops(_ pieces: Set<Int64>) -> some View { modifier(ProducerPops(pieces: pieces)) }
}

/// A slot of a bag: icon, count, name.
public struct ItemSlot: View {
    let key: String
    let qty: Int64
    @Environment(ContentStore.self) private var content

    public init(key: String, qty: Int64) {
        self.key = key
        self.qty = qty
    }

    public var body: some View {
        VStack(spacing: 4) {
            ItemTile(key: key, qty: qty, size: 52)
            Text(verbatim: content.name(key))
                .font(.game(.caption))
                .foregroundStyle(Palette.textSecondary)
                .multilineTextAlignment(.center)
                .lineLimit(2)
        }
        .frame(maxWidth: .infinity)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: content.name(key)))
        .accessibilityValue(Text(verbatim: Format.number(qty)))
    }
}
