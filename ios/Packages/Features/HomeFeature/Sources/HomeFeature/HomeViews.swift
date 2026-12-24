import DesignSystem
import GameContent
import GameState
import SwiftUI

public struct HomeRoutes {
    public var openQuests: () -> Void
    public var openInventory: () -> Void
    public var openSkills: () -> Void
    /// Opens one skill's page (by category key).
    public var openSkill: (String) -> Void

    public init(
        openQuests: @escaping () -> Void, openInventory: @escaping () -> Void,
        openSkills: @escaping () -> Void, openSkill: @escaping (String) -> Void
    ) {
        self.openQuests = openQuests
        self.openInventory = openInventory
        self.openSkills = openSkills
        self.openSkill = openSkill
    }
}

/// What Home summarises (display only).
@MainActor
public enum HomeLogic {
    /// The quest to feature: a claimable one first, else the tutorial step's, else the oldest open.
    public static func featuredQuest(_ snapshot: PlayerSnapshot, content: ContentStore) -> OpenQuestView? {
        let open = snapshot.openQuests.sorted { ($0.unlockedAt, $0.key) < ($1.unlockedAt, $1.key) }
        if let ready = open.first(where: \.ready) { return ready }
        if let step = TutorialGuide.step(snapshot: snapshot, content: content) {
            return open.first { $0.key == step.quest }
        }
        return open.first
    }

    /// The owned meal that restores the most energy.
    public static func bestMeal(_ snapshot: PlayerSnapshot, content: ContentStore) -> ConsumableDef? {
        content.consumables
            .filter { $0.energy > 0 && snapshot.qty($0.item) > 0 }
            .max { ($0.energy, $1.item) < ($1.energy, $0.item) }
    }

    /// Producers shown before "Show all".
    public static let benchLimit = 4

    /// The largest stacks, biggest first.
    public static func topItems(_ snapshot: PlayerSnapshot, limit: Int = 8) -> [(key: String, qty: Int64)] {
        snapshot.inventory.filter { $0.value > 0 }
            .sorted { ($1.value, $0.key) < ($0.value, $1.key) }
            .prefix(limit)
            .map { (key: $0.key, qty: $0.value) }
    }

    public struct RunningJob: Identifiable {
        public let station: InstanceView
        public let job: JobView
        public var id: Int64 { job.id }
    }

    /// Kinds of producer with at least one piece switched on.
    public static func benches(_ snapshot: PlayerSnapshot, content: ContentStore) -> [ProducerGroup] {
        Producers.groups(snapshot, content: content).compactMap { g in
            let on = g.pieces.filter(\.enabled)
            return on.isEmpty ? nil : ProducerGroup(key: g.key, pieces: on)
        }
    }

    /// Equipment still being crafted, soonest first.
    public static func beingCrafted(_ snapshot: PlayerSnapshot, now: Date, limit: Int = 3) -> [InstanceView] {
        snapshot.instances.filter { $0.readyAt > now }.sorted { ($0.readyAt, $0.id) < ($1.readyAt, $1.id) }.prefix(limit).map { $0 }
    }

    /// Head jobs, soonest finish first.
    public static func runningJobs(_ snapshot: PlayerSnapshot, limit: Int = 3) -> [RunningJob] {
        snapshot.instances.compactMap { i in i.queue.first.map { RunningJob(station: i, job: $0) } }
            .sorted { $0.job.endsAt < $1.job.endsAt }
            .prefix(limit)
            .map { $0 }
    }
}

public struct HomeView: View {
    let runner: ActionRunner
    let routes: HomeRoutes
    let toolbar: AnyView
    @State private var showRecent = false
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content

    /// `toolbar`: trailing items owned by the app (profile avatar).
    public init(runner: ActionRunner, routes: HomeRoutes, toolbar: AnyView) {
        self.runner = runner
        self.routes = routes
        self.toolbar = toolbar
    }

    public var body: some View {
        NavigationStack {
            GameScreen(Text("IdleCrafter")) {
                GlyphButton("Recent", .clock) { showRecent = true }
                    .accessibilityIdentifier("home.recent")
            } trailing: {
                toolbar
            } content: {
                if let snap = store.snapshot {
                    StatusHeader(snapshot: snap, runner: runner)
                    FeaturedQuest(snapshot: snap, runner: runner, openQuests: routes.openQuests)
                    BenchesSection(snapshot: snap, routes: routes)
                    AnvilSection(snapshot: snap)
                    InventorySection(snapshot: snap, open: routes.openInventory)
                } else if let e = store.syncError {
                    ErrorBanner(e.message)
                } else {
                    LoadingRows()
                }
            }
            .pullToRefresh { await store.sync() }
            .showsErrors(of: runner)
            .watchesProduction()
            .sheet(isPresented: $showRecent) { RecentView().gameSheet([.medium, .large]) }
        }
        // Home is where the app rests: only big moments make a sound (DESIGN_UI §7).
        .environment(\.quietTaps, true)
    }
}

/// The workshop, with what the player has on a plate below it.
private struct StatusHeader: View {
    let snapshot: PlayerSnapshot
    let runner: ActionRunner
    @Environment(ContentStore.self) private var content

    var body: some View {
        SceneHeader(scene: nil, ambience: .embers, height: 170) {
            VStack(alignment: .leading, spacing: 12) {
                AdaptiveStack {
                    Purse(snapshot.gold)
                    Spacer(minLength: 0)
                    Text("Total level \(snapshot.totalLevel)")
                        .font(Typography.display(15, relativeTo: .subheadline))
                        .foregroundStyle(Palette.textSecondary)
                }
                EnergyBar(energy: snapshot.energy, max: snapshot.energyMax)
                if let meal = HomeLogic.bestMeal(snapshot, content: content), snapshot.energy < snapshot.energyMax {
                    Button {
                        Task {
                            if await runner.run("eat", { try await $0.use(item: meal.item, qty: 1) }) != nil {
                                Feedback.shared.play(.claim)
                            }
                        }
                    } label: {
                        HStack(spacing: 8) {
                            PixelIcon(key: meal.item, size: 24).accessibilityHidden(true)
                            Text("Eat \(content.name(meal.item)) (+\(meal.energy))")
                        }
                    }
                    .buttonStyle(.game(wide: true))
                    .disabled(runner.isBusy("eat"))
                    .accessibilityIdentifier("home.eat")
                    .tutorialHighlight("use_items", subjects: [meal.item])
                }
            }
        }
    }
}

private struct FeaturedQuest: View {
    let snapshot: PlayerSnapshot
    let runner: ActionRunner
    let openQuests: () -> Void
    @Environment(ContentStore.self) private var content
    @Environment(Juice.self) private var juice: Juice?
    @State private var center = CGPoint.zero

    var body: some View {
        if let q = HomeLogic.featuredQuest(snapshot, content: content), let def = content.quest(q.key) {
            VStack(alignment: .leading, spacing: 6) {
                AdaptiveStack {
                    SectionPlate("Quest")
                    Spacer(minLength: 0)
                    Button("All quests", action: openQuests)
                        .buttonStyle(.game())
                        .accessibilityIdentifier("home.quests")
                }
                QuestCard(
                    title: def.name, text: def.text,
                    goals: zip(def.objectives, q.goals).enumerated().map { i, pair in
                        QuestCard.Goal(id: i, label: QuestText.label(pair.0, content: content), current: pair.1.current, target: pair.1.target)
                    },
                    ready: q.ready, isClaiming: runner.isBusy("claim.\(q.key)")
                ) {
                    let from = center
                    Task {
                        if await runner.run("claim.\(q.key)", { try await $0.claimQuest(key: q.key) }) != nil {
                            juice?.payOut(from: from)
                        }
                    }
                }
                .tracksCenter($center)
                .tutorialHighlight(TutorialStep.claim)
            }
        }
    }
}

/// Running producers by kind, each a bench with its tool at work that opens its skill.
private struct BenchesSection: View {
    let snapshot: PlayerSnapshot
    let routes: HomeRoutes
    @State private var showsAll = false
    @Environment(ContentStore.self) private var content

    var body: some View {
        let running = HomeLogic.benches(snapshot, content: content)
        GameSection("Producers") {
            if running.isEmpty {
                Button("Start a producer in Skills", action: routes.openSkills)
                    .buttonStyle(.game(wide: true))
                    .tutorialHighlight("produce_items")
            } else {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 140), spacing: 10)], spacing: 10) {
                    ForEach(showsAll ? running : Array(running.prefix(HomeLogic.benchLimit))) { bench($0) }
                }
                if running.count > HomeLogic.benchLimit {
                    Button { showsAll.toggle() } label: {
                        HStack(spacing: 8) {
                            if showsAll { Text("Show less") } else { Text("Show all \(running.count)") }
                            GlyphIcon(showsAll ? .up : .down, size: 14)
                        }
                    }
                    .buttonStyle(.game(wide: true))
                    .accessibilityIdentifier("home.producers.all")
                }
            }
        }
    }

    private func bench(_ g: ProducerGroup) -> some View {
        let tier = Int(g.pieces.first?.tier ?? 1)
        let skill = content.skillOf(equipment: g.key, tier: tier)
        let states = g.pieces.map { Producers.status($0, snapshot: snapshot, content: content, now: snapshot.serverNow()) }
        let works = states.contains(.working)
        return Button {
            if skill.isEmpty { routes.openSkills() } else { routes.openSkill(skill) }
        } label: {
            VStack(spacing: 8) {
                PixelIcon(key: g.key, size: 52).working(works).producerPops(g.ids).accessibilityHidden(true)
                Text(verbatim: content.name(g.key) + (g.pieces.count > 1 ? " ×\(g.pieces.count)" : ""))
                    .font(Typography.display(14, relativeTo: .subheadline))
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
                Group {
                    if works {
                        Text("Working").foregroundStyle(Palette.success)
                    } else if case .missing(let item)? = states.first(where: { if case .missing = $0 { true } else { false } }) {
                        Text("Waiting for \(content.name(item))").foregroundStyle(Palette.warning)
                    } else if states.contains(.full) {
                        Text("Storage full").foregroundStyle(Palette.warning)
                    } else {
                        Text("Being crafted").foregroundStyle(Palette.accent)
                    }
                }
                .font(.game(.caption))
                .lineLimit(1)
                .minimumScaleFactor(0.7)
            }
            .frame(maxWidth: .infinity)
            .panel(.well, padding: 10)
        }
        .buttonStyle(.card)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("home.producer.\(g.key)")
    }
}

/// What the stations are making, and equipment on its way.
private struct AnvilSection: View {
    let snapshot: PlayerSnapshot
    @Environment(ContentStore.self) private var content

    var body: some View {
        let jobs = HomeLogic.runningJobs(snapshot)
        let making = HomeLogic.beingCrafted(snapshot, now: snapshot.serverNow())
        if !jobs.isEmpty || !making.isEmpty {
            GameSection("Crafting") {
                ForEach(making, id: \.id) { piece in
                    WhenReady(piece.readyAt, snapshot: snapshot) { ready in
                        HStack(spacing: 12) {
                            ItemTile(key: piece.key, size: 32)
                            VStack(alignment: .leading, spacing: 4) {
                                Text(verbatim: content.name(piece.key)).font(.game(.callout))
                                if ready {
                                    Text("Ready").font(.game(.caption)).foregroundStyle(Palette.success)
                                } else {
                                    TimeLeftLine(Text("Being crafted"), end: piece.readyAt, skew: snapshot.clockSkew)
                                }
                            }
                        }
                    }
                }
                ForEach(jobs) { j in
                    let out = j.job.outputs.additionalProperties.keys.sorted().first ?? j.job.recipe
                    HStack(spacing: 12) {
                        ItemTile(key: out, size: 32)
                        // The unit in progress, rolling over locally between syncs (D49).
                        VStack(alignment: .leading, spacing: 4) {
                            TimelineView(TurnoverSchedule(j.job, skew: snapshot.clockSkew)) { ctx in
                                let p = j.job.projected(at: snapshot.serverNow(ctx.date))
                                VStack(alignment: .leading, spacing: 4) {
                                    Text("\(content.name(out)) \(p.done)/\(j.job.count)").font(.game(.callout))
                                    TimedProgressBar(start: p.unitStart, end: p.unitEnd, skew: snapshot.clockSkew)
                                }
                            }
                            if j.job.count > 1 {
                                TimeLeftLine(Text("Batch done in"), end: j.job.endsAt, skew: snapshot.clockSkew)
                            }
                            if j.station.queue.count > 1, let end = j.station.queueEndsAt {
                                TimeLeftLine(Text("Whole queue done in"), end: end, skew: snapshot.clockSkew)
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The biggest stacks and the way into the bag.
private struct InventorySection: View {
    let snapshot: PlayerSnapshot
    let open: () -> Void
    @Environment(ContentStore.self) private var content

    var body: some View {
        let items = HomeLogic.topItems(snapshot)
        GameSection("Inventory") {
            if !items.isEmpty {
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8, alignment: .top), count: 4), spacing: 10) {
                    ForEach(items, id: \.key) { item in
                        Button(action: open) {
                            VStack(spacing: 4) {
                                ItemTile(key: item.key, qty: item.qty)
                                Text(verbatim: content.name(item.key))
                                    .font(.game(.caption))
                                    .foregroundStyle(Palette.textSecondary)
                                    .multilineTextAlignment(.center)
                                    .lineLimit(2)
                                    .accessibilityHidden(true)
                            }
                            .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.card)
                    }
                }
            }
            Button(action: open) {
                HStack(spacing: 8) {
                    GlyphIcon(.bag)
                    Text("Open inventory")
                }
            }
            .buttonStyle(.game(wide: true))
            .accessibilityIdentifier("home.inventory")
            .tutorialHighlight("sell_items", "use_items")
        }
    }
}

/// What happened lately, newest first.
private struct RecentView: View {
    @Environment(GameStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        GameScreen(Text("Recent")) {
            Button("Done") { dismiss() }.buttonStyle(.game())
        } content: {
            if store.recent.isEmpty {
                EmptyState("Nothing yet", glyph: .clock, message: "Things you make, sell and win show up here.")
            } else {
                GameSection {
                    ForEach(store.recent) { line in
                        HStack(spacing: 10) {
                            Group {
                                if let icon = line.icon { PixelIcon(key: icon, size: 22) } else { GlyphIcon(.star, size: 18) }
                            }
                            .frame(width: 24)
                            .accessibilityHidden(true)
                            Text(verbatim: line.text)
                                .font(.game(.callout))
                                .foregroundStyle(line.tone == .great ? Palette.accentLight : Palette.textPrimary)
                            Spacer(minLength: 0)
                            Text(line.at, style: .relative).font(.game(.caption)).foregroundStyle(Palette.textSecondary)
                        }
                        .accessibilityElement(children: .combine)
                    }
                }
            }
        }
    }
}
