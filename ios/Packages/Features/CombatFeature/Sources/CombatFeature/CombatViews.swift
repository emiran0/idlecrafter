import APIClient
import DesignSystem
import GameContent
import GameState
import SwiftUI

/// The Combat tab (DESIGN_UI §4): biomes → difficulty → fight → replay → loot; loadout.
public struct CombatView: View {
    let model: CombatModel
    @Environment(GameStore.self) private var store
    @State private var path: [CombatRoute] = []

    public init(model: CombatModel) {
        self.model = model
    }

    public var body: some View {
        NavigationStack(path: $path) {
            GameScreen(Text("Combat")) {
                if let snap = store.snapshot {
                    HStack(spacing: 14) {
                        HeroSprite(size: 64).padding(4).plate(.well)
                        VStack(alignment: .leading, spacing: 10) {
                            EnergyBar(energy: snap.energy, max: snap.energyMax)
                            NavigationLink(value: CombatRoute.loadout) {
                                GlyphLabel("Loadout and stats", .shield)
                            }
                            .buttonStyle(.game(wide: true))
                            .accessibilityIdentifier("combat.loadout")
                        }
                    }
                    .panel()
                }
                if let e = model.loadError { ErrorBanner(e) }
                if let biomes = model.biomes?.biomes {
                    ForEach(biomes, id: \.key) { b in
                        NavigationLink(value: CombatRoute.biome(b.key)) {
                            BiomeCard(biome: b)
                        }
                        .buttonStyle(.card)
                        .disabled(!b.unlocked)
                        .accessibilityIdentifier("combat.biome.\(b.key)")
                        .tutorialHighlight("clear_biome", "defeat_monsters", subjects: [b.key] + b.monsters)
                    }
                } else if model.loadError == nil {
                    LoadingRows(count: 3)
                }
            }
            .navigationDestination(for: CombatRoute.self) { route in
                switch route {
                case .biome(let key): BiomeScreen(key: key, model: model, path: $path)
                case .battle: BattleScreen(model: model)
                case .loadout: LoadoutScreen(runner: model.gear)
                }
            }
            .pullToRefresh {
                await store.sync()
                await model.load()
            }
            .task { if model.biomes == nil { await model.load() } }
            .onChange(of: CombatModel.Conditions(store.snapshot)) { old, _ in if old != nil { Task { await model.load() } } }
        }
        .popsToRoot { path = [] }
    }
}

enum CombatRoute: Hashable {
    case biome(String)
    case battle
    case loadout
}

struct BiomeCard: View {
    let biome: BiomeView
    @Environment(ContentStore.self) private var content

    var body: some View {
        let def = content.biome(biome.key)
        SceneHeader(
            scene: def?.scene, ambience: biome.unlocked ? def?.ambience.flatMap(Ambience.init) : nil, height: 120
        ) {
            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text(verbatim: content.name(biome.key)).font(Typography.display(19, relativeTo: .headline))
                    Spacer(minLength: 0)
                    GlyphIcon(biome.unlocked ? .right : .lock, size: 18)
                }
                if biome.unlocked {
                    HStack(spacing: 8) {
                        ForEach(biome.monsters.prefix(6), id: \.self) { PixelIcon(key: $0, size: 30) }
                    }
                } else {
                    UnlockText(unlock: def?.unlock)
                }
            }
        }
        .saturation(biome.unlocked ? 1 : 0.15)
        .accessibilityElement(children: .combine)
    }
}

struct UnlockText: View {
    let unlock: UnlockDef?
    @Environment(ContentStore.self) private var content

    var body: some View {
        let parts = (unlock?.levels ?? [:]).sorted { $0.key < $1.key }
            .map { String(localized: "\(content.name($0.key)) level \($0.value)") }
            + (unlock?.quest.map { [String(localized: "quest “\(content.name($0))”")] } ?? [])
        Text("Needs \(parts.formatted(.list(type: .and)))")
            .font(.game(.caption)).foregroundStyle(Palette.textSecondary)
    }
}

struct BiomeScreen: View {
    let key: String
    let model: CombatModel
    @Binding var path: [CombatRoute]
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content

    var body: some View {
        let biome = model.biomes?.biomes.first { $0.key == key }
        GameScreen(Text(verbatim: content.name(key)), back: true) {
            if let b = biome {
                let def = content.biome(key)
                SceneHeader(scene: def?.scene, ambience: def?.ambience.flatMap(Ambience.init)) {
                    Text(verbatim: def?.description ?? "").font(.game(.callout))
                }
                GameSection("Difficulty") {
                    NotchedPicker(
                        selection: Binding(
                            get: { model.selectedDifficulty(b)?.key ?? "" },
                            set: { k in if b.difficulties.contains(where: { $0.key == k && $0.unlocked }) { model.difficulty[key] = k } }),
                        b.difficulties.map { .init($0.key, text: Text(verbatim: $0.key.capitalized)) })
                    ForEach(b.difficulties.filter { !$0.unlocked }, id: \.key) { d in
                        HStack(spacing: 8) {
                            GlyphIcon(.lock, size: 14)
                            Text(verbatim: d.key.capitalized).font(.game(.caption, .bold))
                            UnlockText(unlock: def?.difficulties.first { $0.key == d.key }?.unlock)
                        }
                        .accessibilityElement(children: .combine)
                    }
                    if let d = model.selectedDifficulty(b) {
                        StatRow(label: String(localized: "Energy cost"), value: "\(d.energyCost)")
                        StatRow(label: String(localized: "Monster strength"), value: "×\(Format.stat(d.statMult))")
                        StatRow(label: String(localized: "Loot"), value: "×\(Format.stat(d.lootMult))")
                        StatRow(label: String(localized: "XP"), value: "×\(Format.stat(d.xpMult))")
                    }
                }
                GameSection("Monsters") {
                    ForEach(b.monsters, id: \.self) { m in
                        HStack(spacing: 12) {
                            ItemTile(key: m, size: 36)
                            Text(verbatim: content.name(m))
                            Spacer(minLength: 0)
                            if let def = content.monster(m) {
                                Text("Level \(def.level)").font(.digits(.caption)).foregroundStyle(Palette.textSecondary)
                            }
                        }
                        .accessibilityElement(children: .combine)
                    }
                }
            }
        }
        .bottomShelf {
            if let b = biome, let snap = store.snapshot, let d = model.selectedDifficulty(b) {
                let enough = snap.energy >= Int(d.energyCost)
                VStack(spacing: 8) {
                    if let e = model.runner.error { ErrorBanner(e) }
                    PrimaryButton(enough ? "Fight" : "Not enough energy", glyph: .combat, isLoading: model.runner.isBusy("fight")) {
                        Task {
                            if await model.fight(biome: key, difficulty: d.key) != nil { path.append(.battle) }
                        }
                    }
                    .disabled(!enough)
                    .accessibilityIdentifier("combat.fight")
                    .tutorialHighlight("clear_biome", "defeat_monsters")
                }
            }
        }
        .clearsErrors(of: model.runner)
    }
}

/// The replay and its loot summary.
struct BattleScreen: View {
    let model: CombatModel
    @Environment(GameStore.self) private var store
    /// The battle whose replay has ended.
    @State private var finished: String?

    var body: some View {
        GameScreen(Text("Battle"), back: true) {
            if let report = model.lastBattle {
                BattleReplayView(report: report) {
                    finished = report.id
                    model.isReplaying = false
                }
                .id(report.id)
                if finished == report.id {
                    LootSummary(report: report)
                    if let e = model.runner.error { ErrorBanner(e) }
                    let cost = model.energyCost(biome: report.biome, difficulty: report.difficulty) ?? 0
                    let enough = (store.snapshot?.energy ?? 0) >= cost
                    Button {
                        Task { _ = await model.fight(biome: report.biome, difficulty: report.difficulty) }
                    } label: {
                        GlyphLabel(enough ? "Fight again" : "Not enough energy", .redo)
                    }
                    .buttonStyle(.game(wide: true))
                    .disabled(!enough || model.runner.isBusy("fight"))
                    .accessibilityIdentifier("battle.again")
                }
            }
        }
        // Coming back to an unfinished replay starts it over.
        .onAppear { if let b = model.lastBattle, b.id != finished { model.isReplaying = true } }
        .onDisappear { model.isReplaying = false }
    }
}

/// Plays the server's log back turn by turn in the biome's scene (~0.4 s per turn, tap to
/// skip). Reduce Motion shows the outcome at once (DESIGN_UI §7).
struct BattleReplayView: View {
    let report: BattleReport
    let onFinish: () -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(ContentStore.self) private var content
    @State private var shown = 0
    /// Who is stepping forward, and who is being struck.
    @State private var lunging: String?
    @State private var struck: String?
    @State private var shakes = 0
    @State private var crits = ["player": 0, "monster": 0]
    @State private var over = false

    private static let blows: Set<String> = ["attack", "crit", "dot", "absorbed"]

    var body: some View {
        let hp = report.hp(after: shown)
        let current = shown > 0 && shown <= report.entries.count ? report.entries[shown - 1] : nil
        let biome = content.biome(report.biome)
        VStack(spacing: 0) {
            HStack(alignment: .top, spacing: 12) {
                HealthPlate(title: String(localized: "You"), hp: hp.player, maxHP: report.playerMaxHP)
                HealthPlate(title: content.name(report.monster), hp: hp.monster, maxHP: report.monsterMaxHP)
            }
            .padding(12)
            ZStack(alignment: .bottom) {
                SceneView(key: biome?.scene, ambience: biome?.ambience.flatMap(Ambience.init))
                HStack(alignment: .bottom) {
                    fighter("player", current) { HeroSprite(size: 104) }
                    Spacer(minLength: 0)
                    fighter("monster", current) { PixelIcon(key: report.monster, size: 104).accessibilityHidden(true) }
                }
                .padding(.horizontal, 18)
                .padding(.bottom, 14)
            }
            .frame(height: 230)
            .clipped()
            .modifier(Shake(trigger: shakes))
            .padding(.horizontal, 4)
            HStack(spacing: 10) {
                Text(verbatim: current.map { BattleText.line($0, monster: content.name(report.monster)) } ?? " ")
                    .font(.game(.callout))
                    .contentTransition(.identity)
                    .transaction { $0.animation = nil }
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    .accessibilityAddTraits(.updatesFrequently)
                if !over {
                    Button("Skip") { finish() }
                        .buttonStyle(.game())
                        .accessibilityIdentifier("battle.skip")
                }
            }
            .padding(12)
        }
        .background(PanelBack())
        .contentShape(Rectangle())
        .onTapGesture { if !over { finish() } }
        .task(id: report.id) { await play() }
    }

    private func fighter(_ side: String, _ current: BattleReport.Entry?, @ViewBuilder sprite: () -> some View) -> some View {
        let forward: CGFloat = side == "player" ? 1 : -1
        let fallen = over && (side == "player") != report.won
        // Damage numbers float only while the replay runs.
        let floating = !over && current?.target == side && Self.blows.contains(current?.action ?? "") ? current : nil
        return sprite()
            .brightness(struck == side ? 0.55 : 0)
            .offset(x: lunging == side ? 46 * forward : (struck == side ? -8 * forward : 0))
            .rotationEffect(.degrees(fallen ? -82 * forward : 0))
            .opacity(fallen ? 0.55 : 1)
            .animation(reduceMotion ? nil : .easeIn(duration: 0.35), value: fallen)
            .sparks(trigger: crits[side] ?? 0, count: 20)
            .overlay(alignment: .top) {
                if let f = floating {
                    Text(verbatim: "-\(f.value)")
                        .font(Typography.display(f.action == "crit" ? 34 : 24, relativeTo: .title2))
                        .foregroundStyle(f.action == "crit" ? Palette.energy : Palette.textPrimary)
                        .shadow(color: Palette.outline, radius: 0, x: 2, y: 2)
                        .fixedSize()
                        .offset(y: -30)
                        .transition(.asymmetric(insertion: .offset(y: 26), removal: .opacity))
                        .id(f.id)
                        .accessibilityHidden(true)
                }
            }
            .accessibilityHidden(true)
    }

    private func play() async {
        if reduceMotion || report.entries.isEmpty {
            finish()
            return
        }
        shown = 0
        try? await Task.sleep(for: .milliseconds(450))
        for (i, e) in report.entries.enumerated() {
            guard !Task.isCancelled, !over else { return }
            let blow = Self.blows.contains(e.action)
            if blow, e.actor != e.target {
                withAnimation(.easeIn(duration: 0.1)) { lunging = e.actor }
                try? await Task.sleep(for: .milliseconds(100))
                guard !Task.isCancelled, !over else { return }
            }
            withAnimation(.easeOut(duration: 0.12)) {
                shown = i + 1
                struck = blow ? e.target : nil
            }
            if blow {
                if e.action == "crit" {
                    shakes += 1
                    crits[e.target, default: 0] += 1
                }
                Feedback.shared.play(e.action == "crit" ? .crit : (e.target == "player" ? .hurt : .hit))
            }
            try? await Task.sleep(for: .milliseconds(110))
            withAnimation(.easeOut(duration: 0.14)) {
                lunging = nil
                struck = nil
            }
            try? await Task.sleep(for: .milliseconds(190))
        }
        guard !Task.isCancelled else { return }
        finish()
    }

    private func finish() {
        guard !over else { return }
        shown = report.entries.count
        lunging = nil
        struck = nil
        over = true
        Feedback.shared.play(report.won ? .victory : .defeat)
        onFinish()
    }
}

private struct PanelBack: View {
    var body: some View { Color.clear.panel(padding: 0).accessibilityHidden(true) }
}

/// A few hard pixels sideways on a critical hit.
private struct Shake: ViewModifier {
    let trigger: Int

    func body(content: Content) -> some View {
        content.phaseAnimator([0.0, -7, 6, -4, 0], trigger: trigger) { view, x in
            view.offset(x: x)
        } animation: { _ in .linear(duration: 0.04) }
    }
}

enum BattleText {
    static func line(_ e: BattleReport.Entry, monster: String) -> String {
        let actor = e.actor == "player" ? String(localized: "You") : monster
        switch e.action {
        case "attack": return String(localized: "\(actor) hit for \(e.value)")
        case "crit": return String(localized: "\(actor) landed a critical hit for \(e.value)!")
        case "absorbed": return String(localized: "A shield absorbed \(e.value)")
        case "dot": return String(localized: "\(e.value) damage over time")
        case "heal": return String(localized: "\(actor) healed \(e.value)")
        case "shield": return String(localized: "\(actor) raised a shield of \(e.value)")
        case "stun": return String(localized: "\(actor) stunned the foe for \(e.value) turns")
        case "stunned": return String(localized: "\(actor) is stunned")
        case "buff": return String(localized: "\(actor) grew stronger")
        default: return e.action
        }
    }
}

/// A fighter's name and health.
struct HealthPlate: View {
    let title: String
    let hp: Int64
    let maxHP: Int64

    var body: some View {
        let ratio = Double(hp) / Double(max(maxHP, 1))
        VStack(alignment: .leading, spacing: 5) {
            Text(verbatim: title).font(Typography.display(15, relativeTo: .headline)).lineLimit(1).minimumScaleFactor(0.7)
            ProgressBar(value: ratio, tint: ratio < 0.3 ? Palette.danger : Palette.success)
                .animation(.easeOut(duration: 0.2), value: hp)
            Text(verbatim: "\(hp)/\(maxHP)").font(.digits(.caption)).foregroundStyle(Palette.textSecondary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: title))
        .accessibilityValue(Text("\(hp) of \(maxHP) HP"))
    }
}

/// The outcome; loot drops in one piece at a time.
struct LootSummary: View {
    let report: BattleReport
    @Environment(ContentStore.self) private var content
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var dropped = 0

    var body: some View {
        let items = report.items.sorted { $0.key < $1.key }
        VStack(alignment: .leading, spacing: 12) {
            Text(report.won ? "Victory!" : "Defeated")
                .font(Typography.display(28, relativeTo: .title))
                .foregroundStyle(report.won ? Palette.energy : Palette.danger)
                .accessibilityIdentifier("battle.result")
            Text("\(report.turns) turns · \(report.energySpent) energy").font(.game(.caption)).foregroundStyle(Palette.textSecondary)
            if report.won {
                HStack {
                    GoldLabel(report.gold)
                    Spacer()
                    Text("+\(report.xp) XP").font(.digits(.callout))
                }
                if !items.isEmpty {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 84), spacing: 10, alignment: .top)], alignment: .leading, spacing: 10) {
                        ForEach(Array(items.enumerated()), id: \.element.key) { i, item in
                            VStack(spacing: 4) {
                                ItemTile(key: item.key, qty: item.value, size: 48)
                                Text(verbatim: content.name(item.key)).font(.game(.caption)).multilineTextAlignment(.center)
                                    .accessibilityHidden(true)
                            }
                            .opacity(i < dropped ? 1 : 0)
                            .offset(y: i < dropped || reduceMotion ? 0 : -40)
                        }
                    }
                }
            } else {
                Text("You lost only the energy. Eat a meal, gear up and try again.")
                    .font(.game(.callout)).foregroundStyle(Palette.textSecondary)
            }
        }
        .panel(report.won ? .lit : .wood)
        .task {
            for i in items.indices {
                if !reduceMotion { try? await Task.sleep(for: .milliseconds(180)) }
                withAnimation(reduceMotion ? nil : .bouncy(duration: 0.3)) { dropped = i + 1 }
                if !Task.isCancelled { Feedback.shared.play(.produce) }
            }
        }
    }
}

typealias UpgradeCost = Components.Schemas.UpgradeCostView

/// Worn equipment around the hero, combat stats and upgrades.
struct LoadoutScreen: View {
    let runner: ActionRunner
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @State private var pickingSlot: String?

    var body: some View {
        GameScreen(Text("Loadout"), back: true) {
            if let snap = store.snapshot {
                let slots = content.equipmentSlots
                let half = (slots.count + 1) / 2
                GameSection("Equipped") {
                    HStack(alignment: .center, spacing: 10) {
                        slotColumn(Array(slots.prefix(half)), snap)
                        HeroSprite(size: 112).frame(maxWidth: .infinity)
                        slotColumn(Array(slots.dropFirst(half)), snap)
                    }
                }
                GameSection("Stats") {
                    let stats = snap.combatStats
                    ForEach(content.statNames.filter { stats[$0] != nil }, id: \.self) { s in
                        StatRow(label: StatText.name(s), value: Format.stat(stats[s] ?? 0))
                    }
                }
                let wearable = snap.instances.filter { content.equipment($0.key)?.isWearable == true }
                if !wearable.isEmpty {
                    SectionPlate("Upgrades")
                    ForEach(wearable, id: \.id) { inst in
                        UpgradeRow(instance: inst, snapshot: snap, runner: runner)
                    }
                }
            }
        }
        .showsErrors(of: runner)
        .sheet(item: Binding(get: { pickingSlot.map(SlotID.init) }, set: { pickingSlot = $0?.id })) { s in
            SlotPicker(slot: s.id, runner: runner).gameSheet([.medium, .large])
        }
    }

    private func slotColumn(_ slots: [String], _ snap: PlayerSnapshot) -> some View {
        VStack(spacing: 12) {
            ForEach(slots, id: \.self) { slot in
                let inst = snap.equipped[slot].flatMap(snap.instance)
                Button { pickingSlot = slot } label: {
                    VStack(spacing: 4) {
                        Group {
                            if let inst {
                                PixelIcon(key: inst.key, size: 48)
                            } else {
                                GlyphIcon(.plus, size: 18).opacity(0.35).frame(width: 48, height: 48)
                            }
                        }
                        .padding(6)
                        .plate(.well)
                        Text(verbatim: slot.capitalized).font(.game(.caption)).foregroundStyle(Palette.textSecondary)
                    }
                }
                .buttonStyle(.card)
                .accessibilityElement(children: .ignore)
                .accessibilityAddTraits(.isButton)
                .accessibilityLabel(Text("Change \(slot)"))
                .accessibilityValue(inst.map { Text(verbatim: content.name($0.key)) } ?? Text("Empty"))
                .accessibilityIdentifier("loadout.change.\(slot)")
            }
        }
    }
}

private struct SlotID: Identifiable {
    let id: String
}

struct UpgradeRow: View {
    let instance: InstanceView
    let snapshot: PlayerSnapshot
    let runner: ActionRunner
    @Environment(ContentStore.self) private var content
    @State private var strikes = 0

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                PixelIcon(key: instance.key, size: 40).padding(5).plate(.well).accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: content.name(instance.key)).font(Typography.display(16, relativeTo: .headline))
                    GearState(instance, snapshot: snapshot)
                }
                Spacer(minLength: 0)
                Text(verbatim: "+\(instance.upgradeLevel)")
                    .font(.digits(.title3)).foregroundStyle(Palette.energy)
                    .contentTransition(.numericText(value: Double(instance.upgradeLevel)))
                    .animation(.easeOut(duration: 0.4), value: instance.upgradeLevel)
                    .accessibilityLabel(Text("Upgrade level \(instance.upgradeLevel)"))
                    .accessibilityIdentifier("upgrade.level.\(instance.key)")
            }
            if instance.readyAt > snapshot.serverNow() {
                CraftCountdown(instance.readyAt, snapshot: snapshot)
            } else if let next = instance.nextUpgrade {
                let now = instance.stats?.additionalProperties ?? [:]
                let after = next.stats?.additionalProperties ?? [:]
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(content.statNames.filter { after[$0] != nil }, id: \.self) { s in
                        StatChange(name: StatText.name(s), now: now[s] ?? 0, after: after[s] ?? 0)
                    }
                }
                CostView(
                    next.items.additionalProperties.sorted { $0.key < $1.key }.map {
                        CostView.Line(key: $0.key, need: $0.value, have: snapshot.qty($0.key))
                    },
                    gold: (next.gold, snapshot.gold))
                Button {
                    Task {
                        if await runner.run("upgrade.\(instance.id)", { try await $0.upgrade(instance: instance.id) }) != nil { strikes += 1 }
                    }
                } label: {
                    GlyphLabel("Upgrade to +\(next.level)", .up)
                }
                .buttonStyle(.game(.primary, wide: true))
                .disabled(runner.isBusy("upgrade.\(instance.id)") || !Self.canPay(next, snapshot))
                .accessibilityIdentifier("upgrade.\(instance.key)")
                .tutorialHighlight("upgrade_equipment", subjects: [instance.key])
                .sparks(trigger: strikes, count: 20)
                if !Self.canPay(next, snapshot) {
                    Text(snapshot.gold < next.gold ? "Not enough gold" : "Not enough materials")
                        .font(.game(.caption)).foregroundStyle(Palette.warning)
                }
            } else {
                if let stats = instance.stats?.additionalProperties, !stats.isEmpty {
                    Text(verbatim: StatText.line(stats, order: content.statNames)).font(.game(.callout))
                }
                Text("Maximum level").font(.game(.caption)).foregroundStyle(Palette.textSecondary)
            }
        }
        .panel()
    }

    /// Greys the button out; the server decides.
    private static func canPay(_ next: UpgradeCost, _ snapshot: PlayerSnapshot) -> Bool {
        snapshot.gold >= next.gold && next.items.additionalProperties.allSatisfy { snapshot.qty($0.key) >= $0.value }
    }
}

/// "Attack 4 → 4.32".
private struct StatChange: View {
    let name: String
    let now: Double
    let after: Double

    var body: some View {
        HStack(spacing: 8) {
            Text(verbatim: name).foregroundStyle(Palette.textSecondary)
            Spacer(minLength: 0)
            Text(verbatim: Format.stat(now)).font(.digits(.callout))
            GlyphIcon(.right, size: 12)
            Text(verbatim: Format.stat(after)).font(.digits(.callout)).foregroundStyle(Palette.success)
        }
        .font(.game(.callout))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("\(name) goes from \(Format.stat(now)) to \(Format.stat(after))"))
    }
}

/// Stat keys as words, and lists of them in the content's order.
enum StatText {
    static func name(_ key: String) -> String { key.replacingOccurrences(of: "_", with: " ").capitalized }

    static func line(_ stats: [String: Double], order: [String]) -> String {
        order.compactMap { k in stats[k].map { "\(name(k)) \(Format.stat($0))" } }.joined(separator: " · ")
    }
}

struct SlotPicker: View {
    let slot: String
    let runner: ActionRunner
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        GameScreen(Text(verbatim: slot.capitalized), spacing: 10) {
            Button("Close") { dismiss() }.buttonStyle(.game())
        } content: {
            if let snap = store.snapshot {
                let options = snap.instances.filter { content.equipment($0.key)?.slot == slot }
                if options.isEmpty {
                    EmptyState("Nothing for this slot", glyph: .shield, message: "Craft gear in Skills.")
                }
                ForEach(options, id: \.id) { inst in
                    let worn = snap.equipped[slot] == inst.id
                    Button {
                        Task {
                            if await runner.run("equip.\(inst.id)", { try await $0.equip(instance: inst.id) }) != nil { dismiss() }
                        }
                    } label: {
                        HStack(spacing: 12) {
                            PixelIcon(key: inst.key, size: 40)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(verbatim: content.name(inst.key) + (inst.upgradeLevel > 0 ? " +\(inst.upgradeLevel)" : ""))
                                    .font(Typography.display(16, relativeTo: .headline))
                                Text(verbatim: StatText.line(inst.stats?.additionalProperties ?? [:], order: content.statNames))
                                    .font(.game(.caption)).foregroundStyle(Palette.textSecondary)
                                if inst.readyAt > snap.serverNow() {
                                    TimeLeftLine(Text("Being crafted"), end: inst.readyAt, skew: snap.clockSkew)
                                }
                            }
                            Spacer(minLength: 0)
                            if worn { GlyphIcon(.check) }
                        }
                        .panel(worn ? .lit : .wood, padding: 10)
                    }
                    .buttonStyle(.card)
                    .accessibilityAddTraits(worn ? .isSelected : [])
                    .disabled(runner.isBusy("equip.\(inst.id)") || inst.readyAt > snap.serverNow())
                }
                if let id = snap.equipped[slot] {
                    Button("Unequip") {
                        Task {
                            if await runner.run("unequip.\(id)", { try await $0.unequip(instance: id) }) != nil { dismiss() }
                        }
                    }
                    .buttonStyle(.game(wide: true))
                    .disabled(runner.isBusy("unequip.\(id)"))
                }
            }
        }
        .showsErrors(of: runner)
    }
}
