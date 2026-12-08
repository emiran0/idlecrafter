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
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    if let error = runner.error { ErrorBanner(error) }
                    if let snap = store.snapshot {
                        header(snap)
                        questCard(snap)
                        producers(snap)
                        jobs(snap)
                        recent
                    } else if let e = store.syncError {
                        ErrorBanner(e.message)
                    } else {
                        ProgressView().frame(maxWidth: .infinity)
                    }
                }
                .padding()
            }
            .background(Palette.surface)
            .navigationTitle(Text("IdleCrafter"))
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Button(action: routes.openInventory) {
                        Label("Inventory", systemImage: "bag.fill")
                    }
                    .accessibilityIdentifier("home.inventory")
                    .tutorialHighlight("sell_items", "use_items")
                }
                ToolbarItem(placement: .topBarTrailing) { toolbar }
            }
            .refreshable { await store.sync() }
            .watchesProduction()
        }
    }

    private func header(_ snap: PlayerSnapshot) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            AdaptiveStack {
                GoldLabel(snap.gold).font(.title3.weight(.semibold))
                Spacer(minLength: 0)
                Text("Total level \(snap.totalLevel)").font(.subheadline).foregroundStyle(Palette.textSecondary)
            }
            EnergyBar(energy: snap.energy, max: snap.energyMax)
            if let meal = HomeLogic.bestMeal(snap, content: content), snap.energy < snap.energyMax {
                Button {
                    Task { await runner.run("eat") { try await $0.use(item: meal.item, qty: 1) } }
                } label: {
                    Label("Eat \(content.name(meal.item)) (+\(meal.energy))", systemImage: "fork.knife")
                }
                .buttonStyle(.bordered)
                .disabled(runner.isBusy("eat"))
                .accessibilityIdentifier("home.eat")
                .tutorialHighlight("use_items", subjects: [meal.item])
            }
        }
        .padding()
        .background(Palette.surfaceRaised, in: .rect(cornerRadius: 16))
    }

    @ViewBuilder
    private func questCard(_ snap: PlayerSnapshot) -> some View {
        if let q = HomeLogic.featuredQuest(snap, content: content), let def = content.quest(q.key) {
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text("Quest").font(.caption.weight(.semibold)).foregroundStyle(Palette.textSecondary)
                    Spacer()
                    Button("All quests", action: routes.openQuests).font(.caption).accessibilityIdentifier("home.quests")
                }
                QuestCard(
                    title: def.name, text: def.text,
                    goals: zip(def.objectives, q.goals).enumerated().map { i, pair in
                        QuestCard.Goal(id: i, label: QuestText.label(pair.0, content: content), current: pair.1.current, target: pair.1.target)
                    },
                    ready: q.ready, isClaiming: runner.isBusy("claim.\(q.key)")
                ) {
                    Task { await runner.run("claim.\(q.key)") { try await $0.claimQuest(key: q.key) } }
                }
                .tutorialHighlight(TutorialStep.claim)
            }
        }
    }

    @ViewBuilder
    private func producers(_ snap: PlayerSnapshot) -> some View {
        let running = snap.instances.filter(\.enabled)
        VStack(alignment: .leading, spacing: 8) {
            Text("Producers").font(.headline)
            if running.isEmpty {
                Button("Start a producer in Skills", action: routes.openSkills)
                    .tutorialHighlight("produce_items")
            } else {
                ForEach(running, id: \.id) { i in
                    HStack(spacing: 8) {
                        PixelIcon(key: i.key, size: 28)
                        Text(verbatim: content.name(i.key))
                        Spacer()
                        if let p = content.producer(equipment: i.key, tier: Int(i.tier)) {
                            HStack(spacing: 2) {
                                ForEach(p.outputs.prefix(4), id: \.item) { PixelIcon(key: $0.item, size: 20) }
                            }
                        }
                    }
                    .accessibilityElement(children: .combine)
                }
            }
        }
        .padding()
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Palette.surfaceRaised, in: .rect(cornerRadius: 16))
    }

    @ViewBuilder
    private func jobs(_ snap: PlayerSnapshot) -> some View {
        let jobs = HomeLogic.runningJobs(snap)
        if !jobs.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                Text("Crafting").font(.headline)
                ForEach(jobs) { j in
                    let out = j.job.outputs.additionalProperties.keys.sorted().first ?? j.job.recipe
                    HStack(spacing: 8) {
                        PixelIcon(key: out, size: 28)
                        // The unit in progress, rolling over locally between syncs (D49).
                        TimelineView(.periodic(from: .now, by: 0.5)) { ctx in
                            let p = j.job.projected(at: ctx.date.addingTimeInterval(snap.clockSkew))
                            VStack(alignment: .leading, spacing: 2) {
                                Text("\(content.name(out)) \(p.done)/\(j.job.count)").font(.callout)
                                TimedProgressBar(start: p.unitStart, end: p.unitEnd, skew: snap.clockSkew)
                            }
                        }
                    }
                }
            }
            .padding()
            .background(Palette.surfaceRaised, in: .rect(cornerRadius: 16))
        }
    }

    @ViewBuilder
    private var recent: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Recent").font(.headline)
            if store.recent.isEmpty {
                Text("Nothing yet. Things you make, sell and win show up here.")
                    .font(.callout).foregroundStyle(Palette.textSecondary)
            }
            ForEach(store.recent.prefix(10)) { line in
                HStack(spacing: 8) {
                    if let icon = line.icon { PixelIcon(key: icon, size: 20) }
                    Text(verbatim: line.text)
                        .font(.callout)
                        .foregroundStyle(line.tone == .great ? Palette.accent : Palette.textPrimary)
                    Spacer()
                    Text(line.at, style: .relative).font(.caption2).foregroundStyle(Palette.textSecondary)
                }
                .accessibilityElement(children: .combine)
            }
        }
        .padding()
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Palette.surfaceRaised, in: .rect(cornerRadius: 16))
    }
}
