import DesignSystem
import GameContent
import GameState
import SwiftUI

/// Every producer of one kind on one row: what it is doing, what it uses up, and one lever for
/// all of them. With several, a tap opens each piece.
struct ProducerGroupRow: View {
    let group: ProducerGroup
    let snapshot: PlayerSnapshot
    let runner: ActionRunner
    let onInfo: () -> Void
    let onOpen: () -> Void
    @Environment(ContentStore.self) private var content

    var body: some View {
        WhenReady(group.nextReady(after: snapshot.serverNow()), snapshot: snapshot) { _ in
            let now = snapshot.serverNow()
            let several = group.pieces.count > 1
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    if several {
                        Button(action: onOpen) { title(now) }
                            .buttonStyle(.card)
                            .accessibilityHint(Text("Shows each one"))
                            .accessibilityIdentifier("producer.open.\(group.key)")
                    } else {
                        title(now)
                    }
                    GlyphButton(text: Text("What \(content.name(group.key)) makes"), .info, action: onInfo)
                        .accessibilityIdentifier("producer.info.\(group.key)")
                    ProducerLever(
                        pieces: group.ready(at: now), name: content.name(group.key), all: several, runner: runner
                    )
                    .accessibilityIdentifier("producer.toggle.\(group.key)")
                    .tutorialHighlight(
                        "produce_items", subjects: outputs,
                        // Already producing: the step now just waits for output.
                        satisfied: group.pieces.contains(where: \.enabled))
                }
                CycleStrip(
                    group.pieces, content: content, snapshot: snapshot,
                    working: group.pieces.contains { Producers.status($0, snapshot: snapshot, content: content, now: now) == .working })
                if let next = group.nextReady(after: now) { CraftCountdown(next, snapshot: snapshot) }
            }
            .panel()
        }
    }

    private var outputs: [String] {
        group.pieces.flatMap { content.producer(equipment: $0.key, tier: Int($0.tier))?.outputs.map(\.item) ?? [] }
    }

    private func title(_ now: Date) -> some View {
        let states = group.pieces.map { Producers.status($0, snapshot: snapshot, content: content, now: now) }
        let working = states.count { $0 == .working }
        return HStack(spacing: 12) {
            PixelIcon(key: group.key, size: 44)
                .working(working > 0)
                .padding(5)
                .plate(.well)
                .producerPops(group.ids)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: content.name(group.key) + (states.count > 1 ? " ×\(states.count)" : ""))
                    .font(Typography.display(17, relativeTo: .headline))
                    .multilineTextAlignment(.leading)
                if working > 0 && states.count > 1 {
                    Text("\(working) of \(states.count) working").font(.game(.caption)).foregroundStyle(Palette.success)
                } else {
                    StatusText(status: Self.telling(states))
                }
                if states.count == 1, let piece = group.pieces.first, content.equipment(group.key)?.tiers.count ?? 0 > 1 {
                    Text("Tier \(piece.tier)").font(.game(.caption)).foregroundStyle(Palette.textSecondary)
                }
            }
            Spacer(minLength: 0)
            if states.count > 1 { GlyphIcon(.right, size: 14).opacity(0.7) }
        }
        // Over the row below while something rises off the icon.
        .zIndex(1)
        .accessibilityElement(children: .combine)
    }

    /// The state that says most about a group in which nothing works: a problem before "off".
    static func telling(_ states: [ProducerStatus]) -> ProducerStatus {
        states.first { if case .missing = $0 { true } else { $0 == .full } }
            ?? states.first { $0 == .working } ?? states.first { $0 == .off } ?? .beingCrafted
    }
}

/// "Working", "Waiting for Oil"… in the colour that fits.
struct StatusText: View {
    let status: ProducerStatus
    @Environment(ContentStore.self) private var content

    var body: some View {
        Group {
            switch status {
            case .beingCrafted: Text("Being crafted").foregroundStyle(Palette.accent)
            case .off: Text("Off").foregroundStyle(Palette.textSecondary)
            case .working: Text("Working").foregroundStyle(Palette.success)
            case .missing(let item): Text("Waiting for \(content.name(item))").foregroundStyle(Palette.warning)
            case .full: Text("Storage full").foregroundStyle(Palette.warning)
            }
        }
        .font(.game(.caption))
        .multilineTextAlignment(.leading)
    }
}

/// What producers do, as a picture: used items → how often → items made every time. What takes
/// luck is left to the info sheet. Producers of different speeds get a strip each (D67).
private struct CycleStrip: View {
    let cycles: [Producers.Cycle]
    /// Shows the player's stock under each input when given.
    var snapshot: PlayerSnapshot?
    var working = false
    var size: CGFloat = 28
    @Environment(ContentStore.self) private var content

    init(_ pieces: [InstanceView], content: ContentStore, snapshot: PlayerSnapshot? = nil, working: Bool, size: CGFloat = 28) {
        cycles = Producers.cycles(pieces, content: content)
        self.snapshot = snapshot
        self.working = working
        self.size = size
    }

    init(_ def: ProducerDef) {
        cycles = [Producers.cycle([def], seconds: def.tickSeconds)]
    }

    var body: some View {
        ForEach(cycles) { cycle in
            strip(cycle)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(Text(verbatim: spoken(cycle)))
        }
    }

    private func strip(_ c: Producers.Cycle) -> some View {
        HStack(spacing: 6) {
            ForEach(c.uses) { a in
                VStack(spacing: 2) {
                    amount(a, sign: "−", tint: Palette.accentLight)
                    if let snapshot { StockLabel(item: a.item, snapshot: snapshot) }
                }
            }
            if !c.uses.isEmpty { arrow }
            HStack(spacing: 3) {
                GlyphIcon(.clock, size: 16).working(working)
                Text(verbatim: Self.time(c.seconds)).font(.digits(.caption)).foregroundStyle(Palette.textPrimary)
            }
            .fixedSize()
            if !c.makes.isEmpty { arrow }
            ForEach(c.makes) { amount($0, sign: "+", tint: Palette.success) }
            Spacer(minLength: 0)
        }
    }

    private var arrow: some View { GlyphIcon(.right, size: 12).opacity(0.7) }

    private func amount(_ a: Producers.Cycle.Amount, sign: String, tint: Color) -> some View {
        HStack(spacing: 4) {
            PixelIcon(key: a.item, size: size)
            Text(verbatim: sign + Format.number(a.qty, compact: true)).font(.digits(.callout)).foregroundStyle(tint)
        }
        .fixedSize()
    }

    /// The strip in words, for VoiceOver.
    private func spoken(_ c: Producers.Cycle) -> String {
        func list(_ amounts: [Producers.Cycle.Amount]) -> String {
            amounts.map { "\(Format.number($0.qty)) \(content.name($0.item))" }.formatted(.list(type: .and))
        }
        let every = Duration.seconds(c.seconds).formatted(.units(allowed: [.hours, .minutes, .seconds], width: .wide))
        var parts = [String(localized: "Every \(every)")]
        if !c.uses.isEmpty { parts.append(String(localized: "using \(list(c.uses))")) }
        if !c.makes.isEmpty { parts.append(String(localized: "generating \(list(c.makes))")) }
        if let snapshot {
            for a in c.uses { parts.append(String(localized: "You have \(Format.number(snapshot.qty(a.item)))")) }
        }
        return parts.joined(separator: ", ")
    }

    private static func time(_ seconds: Int64) -> String {
        Duration.seconds(seconds).formatted(.units(allowed: [.hours, .minutes, .seconds], width: .narrow))
    }
}

/// The player's stock of an input, with an arrow for where all running producers take it.
private struct StockLabel: View {
    let item: String
    let snapshot: PlayerSnapshot

    var body: some View {
        let have = snapshot.qty(item)
        let trend = Producers.balance(item, snapshot: snapshot).map { $0.makes - $0.uses } ?? 0
        HStack(spacing: 2) {
            GlyphIcon(.bag, size: 12)
            Text(verbatim: Format.number(have, compact: true)).font(.digits(.caption2))
                .foregroundStyle(have > 0 ? Palette.textSecondary : Palette.warning)
            if trend != 0 { GlyphIcon(trend > 0 ? .up : .down, size: 10) }
        }
        .fixedSize()
    }
}

/// One lever for some pieces: thrown while any of them is on. It moves at once; the server is
/// told piece by piece, and the first refusal stops it.
private struct ProducerLever: View {
    let pieces: [InstanceView]
    let name: String
    let all: Bool
    let runner: ActionRunner
    /// Where the player just put it, until every answer is in.
    @State private var wanted: Bool?

    var body: some View {
        Toggle(isOn: Binding(
            get: { wanted ?? (pieces.contains(where: \.enabled)) },
            set: { on in
                wanted = on
                let ids = pieces.filter { $0.enabled != on }.map(\.id)
                Task {
                    for id in ids {
                        guard await runner.run("enable.\(id)", { try await $0.setEnabled(instance: id, enabled: on) }) != nil else { break }
                    }
                    wanted = nil
                }
            }
        )) {
            all ? Text("Run every \(name)") : Text("Run \(name)")
        }
        .toggleStyle(.lever)
        .disabled(pieces.isEmpty || wanted != nil || pieces.contains { runner.isBusy("enable.\($0.id)") })
    }
}

/// Each piece of a group with its own lever.
struct ProducerPiecesSheet: View {
    let category: String
    let key: String
    let runner: ActionRunner
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        GameScreen(Text(verbatim: content.name(key)), spacing: 10) {
            Button("Done") { dismiss() }.buttonStyle(.game())
        } content: {
            if let snap = store.snapshot,
               let group = Producers.groups(snap, content: content, category: category).first(where: { $0.key == key }) {
                CycleStrip(group.pieces, content: content, snapshot: snap, working: false).panel(.well)
                ForEach(Array(group.pieces.enumerated()), id: \.element.id) { i, piece in
                    WhenReady(piece.readyAt, snapshot: snap) { ready in
                        let status = Producers.status(piece, snapshot: snap, content: content, now: snap.serverNow())
                        VStack(alignment: .leading, spacing: 10) {
                            HStack(spacing: 12) {
                                PixelIcon(key: key, size: 40)
                                    .working(status == .working)
                                    .padding(5)
                                    .plate(.well)
                                    .producerPops([piece.id])
                                    .accessibilityHidden(true)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(verbatim: "\(content.name(key)) \(i + 1)").font(Typography.display(16, relativeTo: .headline))
                                    StatusText(status: status)
                                    if content.equipment(key)?.tiers.count ?? 0 > 1 {
                                        Text("Tier \(piece.tier)").font(.game(.caption)).foregroundStyle(Palette.textSecondary)
                                    }
                                }
                                .accessibilityElement(children: .combine)
                                Spacer(minLength: 0)
                                ProducerLever(pieces: ready ? [piece] : [], name: "\(content.name(key)) \(i + 1)", all: false, runner: runner)
                                    .accessibilityIdentifier("producer.piece.\(piece.id)")
                            }
                            CycleStrip([piece], content: content, working: status == .working, size: 24)
                            CraftCountdown(piece.readyAt, snapshot: snap)
                        }
                        .panel()
                    }
                }
            }
        }
        .showsErrors(of: runner)
        .watchesProduction()
    }
}

/// What a producer makes and with what chance, per tier the player owns.
struct ProducerInfoSheet: View {
    let category: String
    let key: String
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        GameScreen(Text(verbatim: content.name(key))) {
            Button("Done") { dismiss() }.buttonStyle(.game())
        } content: {
            if let text = content.equipment(key)?.description, !text.isEmpty {
                Text(verbatim: text).font(.game(.callout)).panel()
            }
            if let snap = store.snapshot {
                let tiers = Set(snap.instances(of: key).map { Int($0.tier) }).sorted()
                ForEach(tiers, id: \.self) { tier in
                    if let def = content.producer(equipment: key, tier: tier) {
                        GameSection(text: tiers.count > 1 ? Text("Makes at tier \(tier)") : Text("Makes")) {
                            CycleStrip(def)
                            Groove()
                            ForEach(def.outputs, id: \.item) { OutputLine(output: $0) }
                            if let cap = def.storageCap {
                                Groove()
                                Text("Stops when you have \(Format.number(cap)) of an item")
                                    .font(.game(.caption)).foregroundStyle(Palette.textSecondary)
                            }
                        }
                    }
                }
            }
        }
    }
}

private struct OutputLine: View {
    let output: ProducerOutput
    @Environment(ContentStore.self) private var content

    var body: some View {
        HStack(spacing: 12) {
            PixelIcon(key: output.item, size: 30).accessibilityHidden(true)
            Text(verbatim: content.name(output.item) + (output.qty > 1 ? " ×\(output.qty)" : ""))
            Spacer(minLength: 0)
            Text(verbatim: Self.chance(output.chance)).font(.digits(.callout)).foregroundStyle(Palette.energy)
        }
        .accessibilityElement(children: .combine)
    }

    /// Rare finds keep enough digits to not read "0%".
    static func chance(_ p: Double) -> String {
        p.formatted(.percent.precision(p < 0.01 ? .significantDigits(1...2) : .fractionLength(0...1)))
    }
}
