import DesignSystem
import GameContent
import GameState
import SwiftUI

/// The Skills tab (DESIGN_UI §4): a door per category with its level → a category's
/// producers, stations and equipment crafting.
public struct SkillsView: View {
    @State private var runner: ActionRunner
    @State private var path: [String] = []
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content

    /// A skill another screen asked for; taken as soon as it is shown.
    @Binding private var requested: String?

    /// Opens an item's sheet (use, sell, list); the app owns it.
    private let openItem: (String) -> Void

    public init(
        runner: ActionRunner, requested: Binding<String?> = .constant(nil), openItem: @escaping (String) -> Void
    ) {
        self.openItem = openItem
        _runner = State(initialValue: runner)
        _requested = requested
    }

    public var body: some View {
        NavigationStack(path: $path) {
            GameScreen(Text("Skills")) {
                if store.snapshot == nil {
                    LoadingRows()
                } else if content.categories.isEmpty {
                    EmptyState("No skills yet", glyph: .hammer)
                }
                if let snap = store.snapshot {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 156), spacing: 12, alignment: .top)], spacing: 12) {
                        ForEach(content.categories) { c in
                            NavigationLink(value: c.key) {
                                SkillDoor(category: c, snapshot: snap)
                            }
                            .buttonStyle(.card)
                            .accessibilityIdentifier("skills.category.\(c.key)")
                        }
                    }
                }
            }
            .navigationDestination(for: String.self) { key in
                CategoryScreen(category: key, runner: runner, openItem: openItem).id(key)
            }
            .pullToRefresh { await store.sync() }
            .watchesProduction()
        }
        .popsToRoot { path = [] }
        .onChange(of: requested, initial: true) { _, key in
            guard let key else { return }
            path = [key]
            requested = nil
        }
    }
}

/// A skill's scene behind a door frame, with its level on a plate.
struct SkillDoor: View {
    let category: CategoryDef
    let snapshot: PlayerSnapshot
    @Environment(ContentStore.self) private var content

    var body: some View {
        let now = snapshot.serverNow()
        let working = snapshot.instances.contains { i in
            guard content.skillOf(equipment: i.key, tier: Int(i.tier)) == category.key else { return false }
            return !i.queue.isEmpty
                || (i.enabled && Producers.status(i, snapshot: snapshot, content: content, now: now) == .working)
        }
        SceneHeader(
            scene: category.scene, ambience: category.ambience.flatMap(Ambience.init), height: 84
        ) {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 8) {
                    PixelIcon(key: category.icon, size: 28).working(working).accessibilityHidden(true)
                    Text(verbatim: category.name)
                        .font(Typography.display(16, relativeTo: .headline))
                        .lineLimit(1)
                        .minimumScaleFactor(0.65)
                }
                ProgressBar(
                    value: snapshot.levelProgress(category.key), tint: CategoryColor.color(for: category.key), height: 12)
                    .accessibilityHidden(true)
            }
        }
        .overlay(alignment: .topTrailing) {
            Text(verbatim: "\(snapshot.level(category.key))")
                .font(Typography.display(17, relativeTo: .headline))
                .foregroundStyle(Palette.energy)
                .padding(.horizontal, 9)
                .padding(.vertical, 5)
                .plate(.iron)
                .padding(8)
                .accessibilityLabel(Text("Level \(snapshot.level(category.key))"))
        }
        .accessibilityElement(children: .combine)
    }
}

/// One category: the work (producers, stations, equipment to craft) and the items it made.
struct CategoryScreen: View {
    private enum Page { case work, items }

    /// The one sheet over this page.
    private enum Panel: Identifiable {
        case recipes(station: Int64)
        case pieces(String)
        case info(String)

        var id: String {
            switch self {
            case .recipes(let s): "recipes.\(s)"
            case .pieces(let k): "pieces.\(k)"
            case .info(let k): "info.\(k)"
            }
        }
    }

    let category: String
    let runner: ActionRunner
    let openItem: (String) -> Void
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @State private var page = Page.work
    @State private var panel: Panel?

    var body: some View {
        GameScreen(Text(verbatim: content.name(category)), back: true) {
            if let snap = store.snapshot {
                NotchedPicker(selection: $page, [.init(.work, "Work"), .init(.items, "Items")])
                    .accessibilityIdentifier("skill.pages")
                switch page {
                case .work: work(snap)
                case .items: SkillItems(category: category, snapshot: snap, onOpen: openItem)
                }
            }
        }
        .pullToRefresh { await store.sync() }
        .showsErrors(of: runner)
        .watchesProduction()
        .hearsSkill(category)
        .sheet(item: $panel) { p in
            switch p {
            case .recipes(let station): RecipeSheet(station: station, runner: runner).gameSheet()
            case .pieces(let key): ProducerPiecesSheet(category: category, key: key, runner: runner).gameSheet([.medium, .large])
            case .info(let key): ProducerInfoSheet(category: category, key: key).gameSheet([.medium, .large])
            }
        }
    }

    @ViewBuilder
    private func work(_ snap: PlayerSnapshot) -> some View {
        let def = content.categories.first { $0.key == category }
        SceneHeader(scene: def?.scene, ambience: def?.ambience.flatMap(Ambience.init), height: 130) {
            LevelHeader(category: category, snapshot: snap)
        }
        let producers = Producers.groups(snap, content: content, category: category)
        if !producers.isEmpty {
            SectionPlate("Producers")
            ForEach(producers) { g in
                ProducerGroupRow(
                    group: g, snapshot: snap, runner: runner, onInfo: { panel = .info(g.key) }, onOpen: { panel = .pieces(g.key) })
            }
        }
        let stations = SkillsLogic.stations(category: category, snapshot: snap, content: content)
        if !stations.isEmpty {
            SectionPlate("Stations")
            ForEach(stations, id: \.id) { inst in
                StationRow(instance: inst, snapshot: snap, runner: runner) { panel = .recipes(station: inst.id) }
            }
        }
        let owned = SkillsLogic.gear(category: category, snapshot: snap, content: content)
        if !owned.isEmpty {
            SectionPlate("Your gear")
            ForEach(owned, id: \.id) { GearRow(piece: $0, snapshot: snap) }
        }
        let craftable = SkillsLogic.craftable(category: category, snapshot: snap, content: content)
        if !craftable.isEmpty {
            SectionPlate("Craft equipment")
            ForEach(craftable) { def in
                EquipmentCraftRow(def: def, snapshot: snap, runner: runner)
            }
        }
        if producers.isEmpty && stations.isEmpty && owned.isEmpty && craftable.isEmpty {
            EmptyState("Nothing here yet", glyph: .hammer, message: "Craft equipment in other skills to unlock this one.")
        }
    }
}

/// A finished weapon or armour the player owns.
private struct GearRow: View {
    let piece: InstanceView
    let snapshot: PlayerSnapshot
    @Environment(ContentStore.self) private var content

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                PixelIcon(key: piece.key, size: 40).padding(5).plate(.well).accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: content.name(piece.key) + (piece.upgradeLevel > 0 ? " +\(piece.upgradeLevel)" : ""))
                        .font(Typography.display(16, relativeTo: .headline))
                    GearState(piece, snapshot: snapshot)
                }
                Spacer(minLength: 0)
            }
            .accessibilityElement(children: .combine)
        }
        .panel(padding: 10)
        .accessibilityIdentifier("skill.gear.\(piece.key)")
    }
}

/// The skill's level, XP bar and what the next level needs (server values, D50).
struct LevelHeader: View {
    let category: String
    let snapshot: PlayerSnapshot

    var body: some View {
        let level = snapshot.level(category)
        let xp = snapshot.xp(category)
        VStack(alignment: .leading, spacing: 8) {
            AdaptiveStack {
                Text("Level \(level)").font(Typography.display(22, relativeTo: .title2))
                Spacer(minLength: 0)
                Text("\(Format.number(xp)) XP").font(.digits(.callout)).foregroundStyle(Palette.textSecondary)
            }
            ProgressBar(value: snapshot.levelProgress(category), tint: CategoryColor.color(for: category), height: 16)
            Group {
                if let next = snapshot.nextLevelXP(category) {
                    Text("\(Format.number(max(next - xp, 0))) XP to level \(level + 1)")
                } else {
                    Text("Maximum level")
                }
            }
            .font(.game(.caption)).foregroundStyle(Palette.textSecondary)
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("skill.level")
    }
}

/// Name and tier of something the player owns.
private struct GearTitle: View {
    let key: String
    let detail: Text
    var working = false
    @Environment(ContentStore.self) private var content

    var body: some View {
        HStack(spacing: 12) {
            PixelIcon(key: key, size: 44)
                .working(working)
                .padding(5)
                .plate(.well)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: content.name(key)).font(Typography.display(17, relativeTo: .headline))
                detail.font(.game(.caption)).foregroundStyle(Palette.textSecondary)
            }
        }
    }
}

struct StationRow: View {
    let instance: InstanceView
    let snapshot: PlayerSnapshot
    let runner: ActionRunner
    let onAdd: () -> Void
    @Environment(ContentStore.self) private var content

    var body: some View {
        let slots = content.equipment(instance.key)?.tier(Int(instance.tier))?.queueSlots ?? 0
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                GearTitle(
                    key: instance.key, detail: Text("Tier \(instance.tier) · queue \(instance.queue.count)/\(slots)"),
                    working: !instance.queue.isEmpty)
                Spacer(minLength: 0)
                WhenReady(instance.readyAt, snapshot: snapshot) { ready in
                    GlyphButton(text: Text("Add a job to \(content.name(instance.key))"), .plus, action: onAdd)
                        .disabled(instance.queue.count >= slots || !ready)
                        .accessibilityIdentifier("station.add.\(instance.key)")
                        .tutorialHighlight("craft_items", subjects: content.recipes.filter { $0.station == instance.key }.flatMap { $0.outputs.entries.map(\.key) })
                }
            }
            CraftCountdown(instance.readyAt, snapshot: snapshot)
            ForEach(Array(instance.queue.enumerated()), id: \.element.id) { index, job in
                JobRow(station: instance.id, job: job, isHead: index == 0, snapshot: snapshot, runner: runner)
            }
            if instance.queue.count > 1, let end = instance.queueEndsAt {
                TimeLeftLine(Text("Whole queue done in"), end: end, skew: snapshot.clockSkew)
                    .padding(.horizontal, 10)
                    .accessibilityIdentifier("station.queue.left.\(instance.key)")
            }
            // The free places in the queue.
            if slots > instance.queue.count {
                HStack(spacing: 6) {
                    ForEach(instance.queue.count..<slots, id: \.self) { _ in
                        Color.clear.frame(width: 26, height: 26).plate(.well)
                    }
                    Text("Free").font(.game(.caption)).foregroundStyle(Palette.textSecondary)
                }
                .accessibilityHidden(true)
            }
        }
        .panel()
    }
}

struct JobRow: View {
    let station: Int64
    let job: JobView
    let isHead: Bool
    let snapshot: PlayerSnapshot
    let runner: ActionRunner
    @Environment(ContentStore.self) private var content

    var body: some View {
        let output = job.outputs.additionalProperties.keys.sorted().first ?? job.recipe
        HStack(spacing: 10) {
            PixelIcon(key: output, size: 30)
            if isHead {
                // Units roll over locally between syncs (D49); the server's counts win at the next one.
                VStack(alignment: .leading, spacing: 4) {
                    TimelineView(TurnoverSchedule(job, skew: snapshot.clockSkew)) { ctx in
                        let p = job.projected(at: snapshot.serverNow(ctx.date))
                        VStack(alignment: .leading, spacing: 4) {
                            Text("\(content.name(output)) \(p.done)/\(job.count)").font(.game(.callout))
                            TimedProgressBar(start: p.unitStart, end: p.unitEnd, skew: snapshot.clockSkew)
                        }
                    }
                    if job.count > 1 {
                        TimeLeftLine(Text("Batch done in"), end: job.endsAt, skew: snapshot.clockSkew)
                            .accessibilityIdentifier("job.left")
                    }
                }
            } else {
                VStack(alignment: .leading, spacing: 2) {
                    Text("\(content.name(output)) \(job.done)/\(job.count)").font(.game(.callout))
                    Text("Waiting · takes \(Format.duration(job.timeLeft))").font(.game(.caption)).foregroundStyle(Palette.textSecondary)
                }
                Spacer(minLength: 0)
            }
            Button(role: .destructive) {
                Task { await runner.run("cancel.\(job.id)") { try await $0.cancelJob(station: station, job: job.id) } }
            } label: {
                GlyphIcon(.close, size: 14).frame(minWidth: 44, minHeight: 44)
            }
            .buttonStyle(.card)
            .disabled(runner.isBusy("cancel.\(job.id)"))
            .accessibilityLabel(Text("Cancel \(content.name(output)); unmade units are refunded"))
        }
        .padding(.leading, 6)
        .padding(.vertical, 4)
        .panel(.well, padding: 4)
    }
}

struct EquipmentCraftRow: View {
    let def: EquipmentDef
    let snapshot: PlayerSnapshot
    let runner: ActionRunner

    var body: some View {
        let owned = snapshot.instances(of: def.key).count
        VStack(alignment: .leading, spacing: 10) {
            GearTitle(key: def.key, detail: Text("Owned \(owned)/\(def.maxInstances)"))
            ForEach(SkillsLogic.inProgress(def, snapshot: snapshot), id: \.id) { CraftCountdown($0.readyAt, snapshot: snapshot) }
            ForEach(SkillsLogic.craftOptions(def, snapshot: snapshot)) { option in
                Groove()
                CraftOptionView(option: option, snapshot: snapshot, runner: runner)
            }
        }
        .panel()
    }
}

struct CraftOptionView: View {
    let option: SkillsLogic.CraftOption
    let snapshot: PlayerSnapshot
    let runner: ActionRunner
    @State private var strikes = 0

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(option.instance == nil ? "Craft (tier \(option.tier))" : "Upgrade to tier \(option.tier)")
                .font(.game(.callout, .bold))
            CostView(
                SkillsLogic.costLines(option.cost.inputs, snapshot: snapshot),
                gold: option.cost.gold > 0 ? (option.cost.gold, snapshot.gold) : nil)
            ForEach(Array(option.blockers.enumerated()), id: \.offset) { _, b in
                BlockerText(blocker: b)
            }
            Button {
                Task {
                    let done = await runner.run("craft.\(option.id)") {
                        try await $0.craftEquipment(key: option.equipment, tier: option.tier, instance: option.instance)
                    }
                    if done != nil {
                        strikes += 1
                        Feedback.shared.play(.hammer)
                    }
                }
            } label: {
                HStack(spacing: 8) {
                    GlyphIcon(.hammer)
                    Text(option.instance == nil
                        ? "Craft · \(Format.duration(TimeInterval(option.cost.seconds)))"
                        : "Upgrade · \(Format.duration(TimeInterval(option.cost.seconds)))")
                }
            }
            .buttonStyle(.game(.primary, wide: true))
            .disabled(!option.isAvailable || runner.isBusy("craft.\(option.id)"))
            .accessibilityIdentifier("craft.\(option.equipment).\(option.tier)")
            .tutorialHighlight("craft_items", subjects: [option.equipment])
            .sparks(trigger: strikes)
        }
    }
}

struct BlockerText: View {
    let blocker: SkillsLogic.Blocker
    @Environment(ContentStore.self) private var content

    var body: some View {
        HStack(spacing: 8) {
            GlyphIcon(.lock, size: 14)
            Group {
                switch blocker {
                case .level(let c, let n): Text("Needs \(content.name(c)) level \(n)")
                case .stationTier(let n): Text("Needs a tier \(n) station")
                case .missingInputs: Text("Not enough materials")
                case .notEnoughGold: Text("Not enough gold")
                }
            }
        }
        .font(.game(.caption))
        .foregroundStyle(Palette.warning)
        .accessibilityElement(children: .combine)
    }
}

/// A station's recipes: a full-height list, each opening a detail page with everything
/// (inputs with have/need, outputs, time, count) and the Queue button pinned at the bottom.
struct RecipeSheet: View {
    let station: Int64
    let runner: ActionRunner
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            GameScreen(Text("New job"), spacing: 10) {
                Button("Close") { dismiss() }.buttonStyle(.game())
            } content: {
                if let snap = store.snapshot, let inst = snap.instance(station) {
                    let recipes = content.recipes.filter { $0.station == inst.key }
                    if recipes.isEmpty {
                        EmptyState("No recipes", glyph: .book)
                    }
                    ForEach(recipes) { r in
                        let blockers = SkillsLogic.recipeBlockers(r, stationTier: Int(inst.tier), snapshot: snap)
                        NavigationLink {
                            RecipeDetail(station: station, recipe: r, runner: runner) { dismiss() }
                        } label: {
                            HStack(spacing: 12) {
                                ItemTile(key: r.outputs.entries.first?.key ?? r.key, size: 36)
                                    .saturation(blockers.isEmpty ? 1 : 0.2)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(verbatim: r.name).font(Typography.display(16, relativeTo: .headline))
                                    Text(blockers.isEmpty ? "Can craft" : "Can't craft yet")
                                        .font(.game(.caption))
                                        .foregroundStyle(blockers.isEmpty ? Palette.success : Palette.textSecondary)
                                }
                                Spacer(minLength: 0)
                                GlyphIcon(.right, size: 16)
                            }
                            .panel(padding: 10)
                        }
                        .buttonStyle(.card)
                        .accessibilityIdentifier("recipe.\(r.key)")
                    }
                }
            }
        }
        .clearsErrors(of: runner)
    }
}

/// Choose a count for a recipe (inputs are taken when queued).
struct RecipeDetail: View {
    let station: Int64
    let recipe: RecipeDef
    let runner: ActionRunner
    let onQueued: () -> Void
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @State private var count: Int64 = 1

    var body: some View {
        GameScreen(Text(verbatim: recipe.name), back: true) {
            if let snap = store.snapshot, let inst = snap.instance(station) {
                let blockers = SkillsLogic.recipeBlockers(recipe, stationTier: Int(inst.tier), snapshot: snap)
                let most = SkillsLogic.maxCount(recipe, snapshot: snap)
                GameSection {
                    QuantityField("Count", value: $count, in: 1...max(most, 1))
                        .accessibilityIdentifier("recipe.count")
                    GlyphLabel("Takes \(Format.duration(TimeInterval(recipe.seconds * count)))", .clock)
                        .font(.game(.callout))
                    ForEach(Array(blockers.enumerated()), id: \.offset) { _, b in BlockerText(blocker: b) }
                }
                GameSection("You need") {
                    CostView(SkillsLogic.costLines(recipe.inputs, times: count, snapshot: snap))
                }
                GameSection("You get") {
                    ForEach(recipe.outputs.entries, id: \.key) { out in
                        HStack(spacing: 12) {
                            PixelIcon(key: out.key, size: 32)
                            Text(verbatim: content.name(out.key))
                            Spacer(minLength: 0)
                            Text(verbatim: "× \(Format.number(out.qty * count))").font(.digits(.body))
                        }
                        .accessibilityElement(children: .combine)
                    }
                }
                if let error = runner.error { ErrorBanner(error) }
            }
        }
        // Always visible, whatever the scroll position.
        .bottomShelf {
            PrimaryButton("Queue \(count)", glyph: .hammer, isLoading: runner.isBusy("queue.\(station)")) {
                Task { await queue() }
            }
            .disabled(!canQueue)
            .accessibilityIdentifier("recipe.queue")
        }
    }

    private var canQueue: Bool {
        guard let snap = store.snapshot, let inst = snap.instance(station), !runner.isBusy("queue.\(station)")
        else { return false }
        return SkillsLogic.recipeBlockers(recipe, stationTier: Int(inst.tier), snapshot: snap).isEmpty
            && SkillsLogic.maxCount(recipe, snapshot: snap) >= count
    }

    private func queue() async {
        if await runner.run("queue.\(station)", { try await $0.queueJob(station: station, recipe: recipe.key, count: count) }) != nil {
            Feedback.shared.play(.hammer)
            onQueued()
        }
    }
}
