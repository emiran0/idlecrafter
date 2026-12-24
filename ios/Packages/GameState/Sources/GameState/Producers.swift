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

    /// An item some pieces use up: how much per minute (server-computed, D44), and
    /// the most one roll takes, below which there is too little.
    public struct Need: Equatable, Sendable {
        public let item: String
        public let perMinute: Double?
        public let atOnce: Int64

        public init(item: String, perMinute: Double?, atOnce: Int64) {
            self.item = item
            self.perMinute = perMinute
            self.atOnce = atOnce
        }
    }

    /// What `pieces` use up together: the ones switched on, or all of them while none is.
    public static func needs(_ pieces: [InstanceView], content: ContentStore) -> [Need] {
        let on = pieces.filter(\.enabled)
        var most: [String: Int64] = [:]
        var rate: [String: Double] = [:]
        for piece in on.isEmpty ? pieces : on {
            for i in content.producer(equipment: piece.key, tier: Int(piece.tier))?.inputs.entries ?? [] {
                most[i.key] = max(most[i.key] ?? 0, i.qty)
            }
            for (item, use) in piece.usesPerMinute?.additionalProperties ?? [:] { rate[item, default: 0] += use }
        }
        return most.sorted { $0.key < $1.key }.map { Need(item: $0.key, perMinute: rate[$0.key], atOnce: $0.value) }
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
