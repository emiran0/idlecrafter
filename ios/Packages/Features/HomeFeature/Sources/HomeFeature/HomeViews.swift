import DesignSystem
import GameContent
import GameState
import SwiftUI

public struct HomeRoutes {
    public var openQuests: () -> Void
    public var openInventory: () -> Void
    public var openSkills: () -> Void

    public init(openQuests: @escaping () -> Void, openInventory: @escaping () -> Void, openSkills: @escaping () -> Void) {
        self.openQuests = openQuests
        self.openInventory = openInventory
        self.openSkills = openSkills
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

    public struct RunningJob: Identifiable {
        public let station: InstanceView
        public let job: JobView
        public var id: Int64 { job.id }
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
                GlyphButton("Inventory", .bag, action: routes.openInventory)
                    .accessibilityIdentifier("home.inventory")
                    .tutorialHighlight("sell_items", "use_items")
            } trailing: {
                toolbar
            } content: {
                if let error = runner.error { ErrorBanner(error) }
                if let snap = store.snapshot {
                    StatusHeader(snapshot: snap, runner: runner)
                    FeaturedQuest(snapshot: snap, runner: runner, openQuests: routes.openQuests)
                    BenchesSection(snapshot: snap, openSkills: routes.openSkills)
                    AnvilSection(snapshot: snap)
                    RecentSection()
                } else if let e = store.syncError {
                    ErrorBanner(e.message)
                } else {
                    LoadingRows()
                }
            }
            .refreshable { await store.sync() }
            .watchesProduction()
        }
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

/// Running producers, each a bench with its tool at work.
private struct BenchesSection: View {
    let snapshot: PlayerSnapshot
    let openSkills: () -> Void
    @Environment(ContentStore.self) private var content

    var body: some View {
        let running = snapshot.instances.filter(\.enabled)
        GameSection("Producers") {
            if running.isEmpty {
                Button("Start a producer in Skills", action: openSkills)
                    .buttonStyle(.game(wide: true))
                    .tutorialHighlight("produce_items")
            } else {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 140), spacing: 10)], spacing: 10) {
                    ForEach(running, id: \.id) { bench($0) }
                }
            }
        }
    }

    private func bench(_ i: InstanceView) -> some View {
        let outputs = content.producer(equipment: i.key, tier: Int(i.tier))?.outputs ?? []
        return VStack(spacing: 8) {
            PixelIcon(key: i.key, size: 52).working(true)
            Text(verbatim: content.name(i.key))
                .font(Typography.display(14, relativeTo: .subheadline))
                .lineLimit(1)
                .minimumScaleFactor(0.7)
            HStack(spacing: 6) {
                ForEach(outputs.prefix(4), id: \.item) { o in
                    PixelIcon(key: o.item, size: 22).producedPop(o.item)
                }
            }
        }
        .frame(maxWidth: .infinity)
        .panel(.well, padding: 10)
        .accessibilityElement(children: .combine)
    }
}

/// What the stations are making.
private struct AnvilSection: View {
    let snapshot: PlayerSnapshot
    @Environment(ContentStore.self) private var content

    var body: some View {
        let jobs = HomeLogic.runningJobs(snapshot)
        if !jobs.isEmpty {
            GameSection("Crafting") {
                ForEach(jobs) { j in
                    let out = j.job.outputs.additionalProperties.keys.sorted().first ?? j.job.recipe
                    HStack(spacing: 12) {
                        ItemTile(key: out, size: 32)
                        // The unit in progress, rolling over locally between syncs (D49).
                        TimelineView(TurnoverSchedule(j.job, skew: snapshot.clockSkew)) { ctx in
                            let p = j.job.projected(at: snapshot.serverNow(ctx.date))
                            VStack(alignment: .leading, spacing: 4) {
                                Text("\(content.name(out)) \(p.done)/\(j.job.count)").font(.game(.callout))
                                TimedProgressBar(start: p.unitStart, end: p.unitEnd, skew: snapshot.clockSkew)
                            }
                        }
                    }
                }
            }
        }
    }
}

private struct RecentSection: View {
    @Environment(GameStore.self) private var store

    var body: some View {
        GameSection("Recent") {
            if store.recent.isEmpty {
                Text("Nothing yet. Things you make, sell and win show up here.")
                    .font(.game(.callout)).foregroundStyle(Palette.textSecondary)
            }
            ForEach(store.recent.prefix(10)) { line in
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
