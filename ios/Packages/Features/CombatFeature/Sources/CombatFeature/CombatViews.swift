import DesignSystem
import GameContent
import GameState
import SwiftUI

/// The Combat tab (DESIGN_UI §4): biomes → difficulty → fight → replay → loot; loadout.
public struct CombatView: View {
    let model: CombatModel
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @State private var path: [CombatRoute] = []

    public init(model: CombatModel) {
        self.model = model
    }

    public var body: some View {
        NavigationStack(path: $path) {
            List {
                if let snap = store.snapshot {
                    Section {
                        EnergyBar(energy: snap.energy, max: snap.energyMax)
                        NavigationLink(value: CombatRoute.loadout) {
                            Label("Loadout and stats", systemImage: "shield.lefthalf.filled")
                        }
                        .accessibilityIdentifier("combat.loadout")
                    }
                }
                if let e = model.loadError { ErrorBanner(e) }
                if let biomes = model.biomes?.biomes {
                    Section("Biomes") {
                        ForEach(biomes, id: \.key) { b in
                            NavigationLink(value: CombatRoute.biome(b.key)) {
                                BiomeRow(biome: b)
                            }
                            .disabled(!b.unlocked)
                            .accessibilityIdentifier("combat.biome.\(b.key)")
                            .tutorialHighlight("clear_biome", "defeat_monsters", subjects: [b.key] + b.monsters)
                        }
                    }
                } else if model.loadError == nil {
                    LoadingRows(count: 3)
                }
            }
            .navigationTitle(Text("Combat"))
            .navigationDestination(for: CombatRoute.self) { route in
                switch route {
                case .biome(let key): BiomeScreen(key: key, model: model, path: $path)
                case .battle: BattleScreen(model: model, path: $path)
                case .loadout: LoadoutScreen(runner: model.runner)
                }
            }
            .refreshable {
                await store.sync()
                await model.load()
            }
            .task { if model.biomes == nil { await model.load() } }
            .onChange(of: store.snapshot?.energy) { _, _ in Task { await model.load() } }
        }
    }
}

enum CombatRoute: Hashable {
    case biome(String)
    case battle
    case loadout
}

struct BiomeRow: View {
    let biome: BiomeView
    @Environment(ContentStore.self) private var content

    var body: some View {
        HStack(spacing: 12) {
            PixelIcon(key: biome.key, size: 44)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: content.name(biome.key)).font(.headline)
                if biome.unlocked {
                    HStack(spacing: 2) {
                        ForEach(biome.monsters.prefix(6), id: \.self) { PixelIcon(key: $0, size: 18) }
                    }
                } else {
                    UnlockText(unlock: content.biome(biome.key)?.unlock)
                }
            }
            Spacer()
            if !biome.unlocked { Image(systemName: "lock.fill").foregroundStyle(Palette.textSecondary) }
        }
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
            .font(.caption).foregroundStyle(Palette.textSecondary)
    }
}

struct BiomeScreen: View {
    let key: String
    let model: CombatModel
    @Binding var path: [CombatRoute]
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content

    var body: some View {
        List {
            if let b = model.biomes?.biomes.first(where: { $0.key == key }), let snap = store.snapshot {
                Section {
                    HStack(spacing: 16) {
                        PixelIcon(key: key, size: 64)
                        Text(verbatim: content.biome(key)?.description ?? "").font(.callout)
                    }
                }
                Section("Difficulty") {
                    Picker("Difficulty", selection: Binding(
                        get: { model.selectedDifficulty(b)?.key ?? "" },
                        set: { model.difficulty[key] = $0 }
                    )) {
                        ForEach(b.difficulties, id: \.key) { d in
                            Text(verbatim: d.key.capitalized).tag(d.key)
                        }
                    }
                    .pickerStyle(.segmented)
                    ForEach(b.difficulties.filter { !$0.unlocked }, id: \.key) { d in
                        HStack {
                            Text(verbatim: d.key.capitalized).font(.caption.weight(.semibold))
                            UnlockText(unlock: content.biome(key)?.difficulties.first { $0.key == d.key }?.unlock)
                        }
                    }
                    if let d = model.selectedDifficulty(b) {
                        StatRow(label: String(localized: "Energy cost"), value: "\(d.energyCost)")
                        StatRow(label: String(localized: "Monster strength"), value: "×\(Format.stat(d.statMult))")
                        StatRow(label: String(localized: "Loot"), value: "×\(Format.stat(d.lootMult))")
                        StatRow(label: String(localized: "XP"), value: "×\(Format.stat(d.xpMult))")
                    }
                }
                Section("Monsters") {
                    ForEach(b.monsters, id: \.self) { m in
                        HStack(spacing: 12) {
                            PixelIcon(key: m, size: 32)
                            Text(verbatim: content.name(m))
                            Spacer()
                            if let def = content.monster(m) {
                                Text("Level \(def.level)").font(.caption).foregroundStyle(Palette.textSecondary)
                            }
                        }
                        .accessibilityElement(children: .combine)
                    }
                }
                Section {
                    if let e = model.runner.error { ErrorBanner(e) }
                    if let d = model.selectedDifficulty(b) {
                        let enough = snap.energy >= Int(d.energyCost)
                        PrimaryButton(enough ? "Fight" : "Not enough energy", isLoading: model.runner.isBusy("fight")) {
                            Task {
                                if await model.fight(biome: key, difficulty: d.key) != nil {
                                    path.append(.battle)
                                }
                            }
                        }
                        .disabled(!enough)
                        .accessibilityIdentifier("combat.fight")
                        .tutorialHighlight("clear_biome", "defeat_monsters")
                    }
                }
            }
        }
        .navigationTitle(Text(verbatim: content.name(key)))
    }
}

/// The replay and its loot summary.
struct BattleScreen: View {
    let model: CombatModel
    @Binding var path: [CombatRoute]
    @Environment(ContentStore.self) private var content
    @State private var finished = false

    var body: some View {
        ScrollView {
            if let report = model.lastBattle {
                VStack(spacing: 20) {
                    BattleReplayView(report: report) { finished = true }
                    if finished {
                        LootSummary(report: report)
                        Button {
                            Task {
                                finished = false
                                _ = await model.fight(biome: report.biome, difficulty: report.difficulty)
                            }
                        } label: {
                            Label("Fight again", systemImage: "arrow.clockwise").frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.bordered)
                        .disabled(model.runner.isBusy("fight"))
                        .accessibilityIdentifier("battle.again")
                        if let e = model.runner.error { ErrorBanner(e) }
                    }
                }
                .padding()
                .id(report.id)
            }
        }
        .navigationTitle(Text("Battle"))
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// Plays the server's log back turn by turn (~0.4 s per turn, tap to skip). Reduce Motion
/// shows the outcome at once (DESIGN_UI §5).
struct BattleReplayView: View {
    let report: BattleReport
    let onFinish: () -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(ContentStore.self) private var content
    @State private var shown = 0
    @State private var hit: String?

    var body: some View {
        let hp = report.hp(after: shown)
        let current = shown > 0 && shown <= report.entries.count ? report.entries[shown - 1] : nil
        // Damage numbers float only while the replay runs.
        let floating = shown < report.entries.count ? current : nil
        VStack(spacing: 16) {
            HStack(alignment: .top) {
                FighterView(
                    title: String(localized: "You"), icon: nil, hp: hp.player, maxHP: report.playerMaxHP,
                    isHit: hit == "player", floating: floating?.target == "player" ? floating : nil)
                Text("vs").font(Typography.display(18)).padding(.top, 40)
                FighterView(
                    title: content.name(report.monster), icon: report.monster, hp: hp.monster, maxHP: report.monsterMaxHP,
                    isHit: hit == "monster", floating: floating?.target == "monster" ? floating : nil)
            }
            if let current {
                Text(verbatim: BattleText.line(current, monster: content.name(report.monster)))
                    .font(.callout)
                    .frame(maxWidth: .infinity)
                    .accessibilityAddTraits(.updatesFrequently)
            }
            if shown < report.entries.count {
                Button("Skip") { finish() }
                    .accessibilityIdentifier("battle.skip")
            }
        }
        .contentShape(Rectangle())
        .onTapGesture { if shown < report.entries.count { finish() } }
        .task(id: report.id) {
            if reduceMotion || report.entries.isEmpty {
                finish()
                return
            }
            shown = 0
            for i in 1...report.entries.count {
                try? await Task.sleep(for: .milliseconds(400))
                guard !Task.isCancelled, shown < report.entries.count else { return }
                withAnimation(.easeOut(duration: 0.15)) {
                    shown = i
                    hit = report.entries[i - 1].target
                }
                try? await Task.sleep(for: .milliseconds(150))
                hit = nil
            }
            onFinish()
        }
    }

    private func finish() {
        shown = report.entries.count
        hit = nil
        onFinish()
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

struct FighterView: View {
    let title: String
    let icon: String?
    let hp: Int64
    let maxHP: Int64
    let isHit: Bool
    let floating: BattleReport.Entry?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        VStack(spacing: 8) {
            ZStack {
                Group {
                    if let icon {
                        PixelIcon(key: icon, size: 96)
                    } else {
                        Image(systemName: "figure.fencing").font(.system(size: 64)).frame(width: 96, height: 96)
                    }
                }
                .offset(x: isHit && !reduceMotion ? 6 : 0)
                .colorMultiply(isHit ? Palette.danger : .white)
                if let f = floating, ["attack", "crit", "dot", "absorbed"].contains(f.action) {
                    Text(verbatim: "-\(f.value)")
                        .font(.title3.weight(.heavy))
                        .foregroundStyle(f.action == "crit" ? Palette.warning : Palette.danger)
                        .offset(y: -56)
                        .transition(.move(edge: .bottom).combined(with: .opacity))
                        .id(f.id)
                        .accessibilityHidden(true)
                }
            }
            Text(verbatim: title).font(.headline).lineLimit(1)
            ProgressBar(value: Double(hp) / Double(max(maxHP, 1)), tint: Palette.success)
                .frame(width: 110)
            Text(verbatim: "\(hp)/\(maxHP)").font(.caption.monospacedDigit())
        }
        .frame(maxWidth: .infinity)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: title))
        .accessibilityValue(Text("\(hp) of \(maxHP) HP"))
    }
}

struct LootSummary: View {
    let report: BattleReport
    @Environment(ContentStore.self) private var content

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(report.won ? "Victory!" : "Defeated")
                .font(Typography.display(24, relativeTo: .title))
                .foregroundStyle(report.won ? Palette.success : Palette.danger)
                .accessibilityIdentifier("battle.result")
            Text("\(report.turns) turns · \(report.energySpent) energy").font(.caption).foregroundStyle(Palette.textSecondary)
            if report.won {
                HStack {
                    GoldLabel(report.gold)
                    Spacer()
                    Text("+\(report.xp) XP").font(.callout.weight(.semibold))
                }
                ForEach(report.items.sorted { $0.key < $1.key }, id: \.key) { item, qty in
                    HStack(spacing: 8) {
                        ItemTile(key: item, qty: qty, size: 28)
                        Text(verbatim: content.name(item))
                    }
                }
            } else {
                Text("You lost only the energy. Eat a meal, gear up and try again.")
                    .font(.callout).foregroundStyle(Palette.textSecondary)
            }
        }
        .padding()
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Palette.surfaceRaised, in: .rect(cornerRadius: 16))
    }
}

/// Worn equipment by slot, combat stats and upgrades.
struct LoadoutScreen: View {
    let runner: ActionRunner
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @State private var pickingSlot: String?

    var body: some View {
        List {
            if let e = runner.error { ErrorBanner(e) }
            if let snap = store.snapshot {
                Section("Equipped") {
                    ForEach(content.equipmentSlots, id: \.self) { slot in
                        let id = snap.equipped[slot]
                        let inst = id.flatMap(snap.instance)
                        HStack(spacing: 12) {
                            if let inst {
                                PixelIcon(key: inst.key, size: 36)
                                VStack(alignment: .leading) {
                                    Text(verbatim: content.name(inst.key))
                                    Text(verbatim: slot.capitalized).font(.caption).foregroundStyle(Palette.textSecondary)
                                }
                            } else {
                                RoundedRectangle(cornerRadius: 6).strokeBorder(style: .init(dash: [4])).frame(width: 36, height: 36)
                                Text(verbatim: slot.capitalized).foregroundStyle(Palette.textSecondary)
                            }
                            Spacer()
                            if let inst {
                                Button("Unequip") {
                                    Task { await runner.run("unequip.\(inst.id)") { try await $0.unequip(instance: inst.id) } }
                                }
                                .buttonStyle(.borderless)
                                .disabled(runner.isBusy("unequip.\(inst.id)"))
                            }
                            Button("Change") { pickingSlot = slot }
                                .buttonStyle(.borderless)
                                .accessibilityIdentifier("loadout.change.\(slot)")
                        }
                        .accessibilityElement(children: .contain)
                    }
                }
                Section("Stats") {
                    let stats = snap.combatStats
                    ForEach(content.statNames.filter { stats[$0] != nil }, id: \.self) { s in
                        StatRow(label: s.replacingOccurrences(of: "_", with: " ").capitalized, value: Format.stat(stats[s] ?? 0))
                    }
                }
                let wearable = snap.instances.filter { content.equipment($0.key)?.isWearable == true }
                if !wearable.isEmpty {
                    Section("Upgrades") {
                        ForEach(wearable, id: \.id) { inst in
                            UpgradeRow(instance: inst, snapshot: snap, runner: runner)
                        }
                    }
                }
            }
        }
        .navigationTitle(Text("Loadout"))
        .sheet(item: Binding(get: { pickingSlot.map(SlotID.init) }, set: { pickingSlot = $0?.id })) { s in
            SlotPicker(slot: s.id, runner: runner)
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

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 12) {
                PixelIcon(key: instance.key, size: 32)
                Text(verbatim: content.name(instance.key))
                Spacer()
                Text(verbatim: "+\(instance.upgradeLevel)").font(.headline.monospacedDigit())
            }
            if let next = instance.nextUpgrade {
                CostView(
                    next.items.additionalProperties.sorted { $0.key < $1.key }.map {
                        CostView.Line(key: $0.key, need: $0.value, have: snapshot.qty($0.key))
                    },
                    gold: (next.gold, snapshot.gold))
                Button {
                    Task { await runner.run("upgrade.\(instance.id)") { try await $0.upgrade(instance: instance.id) } }
                } label: {
                    Label("Upgrade to +\(next.level)", systemImage: "arrow.up.circle.fill").frame(maxWidth: .infinity, minHeight: 36)
                }
                .buttonStyle(.borderedProminent)
                .disabled(runner.isBusy("upgrade.\(instance.id)"))
                .tutorialHighlight("upgrade_equipment", subjects: [instance.key])
            } else {
                Text("Maximum level").font(.caption).foregroundStyle(Palette.textSecondary)
            }
        }
    }
}

struct SlotPicker: View {
    let slot: String
    let runner: ActionRunner
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                if let snap = store.snapshot {
                    let options = snap.instances.filter { content.equipment($0.key)?.slot == slot }
                    if options.isEmpty {
                        EmptyState("Nothing for this slot", systemImage: "shield", message: "Craft gear in Skills.")
                    }
                    ForEach(options, id: \.id) { inst in
                        Button {
                            Task {
                                if await runner.run("equip.\(inst.id)", { try await $0.equip(instance: inst.id) }) != nil { dismiss() }
                            }
                        } label: {
                            HStack(spacing: 12) {
                                PixelIcon(key: inst.key, size: 36)
                                VStack(alignment: .leading) {
                                    Text(verbatim: content.name(inst.key)).foregroundStyle(Palette.textPrimary)
                                    let stats = content.equipment(inst.key)?.tier(Int(inst.tier))?.stats ?? [:]
                                    Text(verbatim: stats.sorted { $0.key < $1.key }.map { "\($0.key) \(Format.stat($0.value))" }.joined(separator: " · "))
                                        .font(.caption).foregroundStyle(Palette.textSecondary)
                                }
                                Spacer()
                                if snap.equipped[slot] == inst.id { Image(systemName: "checkmark").foregroundStyle(Palette.accent) }
                            }
                        }
                        .disabled(runner.isBusy("equip.\(inst.id)") || inst.readyAt > snap.serverNow())
                    }
                    if let e = runner.error { ErrorBanner(e) }
                }
            }
            .navigationTitle(Text(verbatim: slot.capitalized))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } } }
        }
        .presentationDetents([.medium, .large])
    }
}
