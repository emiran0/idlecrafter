import DesignSystem
import GameContent
import GameState
import SwiftUI

/// The Skills tab (DESIGN_UI §4): categories with level and XP → a category's producers,
/// stations and equipment crafting.
public struct SkillsView: View {
    @State private var runner: ActionRunner
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content

    public init(runner: ActionRunner) {
        _runner = State(initialValue: runner)
    }

    public var body: some View {
        NavigationStack {
            List {
                if store.snapshot == nil {
                    LoadingRows()
                } else if content.categories.isEmpty {
                    EmptyState("No skills yet", systemImage: "hammer")
                }
                if let snap = store.snapshot {
                    ForEach(content.categories) { c in
                        NavigationLink(value: c.key) {
                            CategoryRow(category: c, snapshot: snap)
                        }
                        .accessibilityIdentifier("skills.category.\(c.key)")
                    }
                }
            }
            .navigationTitle(Text("Skills"))
            .navigationDestination(for: String.self) { key in
                CategoryScreen(category: key, runner: runner)
            }
            .refreshable { await store.sync() }
        }
    }
}

struct CategoryRow: View {
    let category: CategoryDef
    let snapshot: PlayerSnapshot

    var body: some View {
        let level = snapshot.level(category.key)
        let xp = snapshot.xp(category.key)
        HStack(spacing: 12) {
            PixelIcon(key: category.icon, size: 40)
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: category.name).font(.headline)
                XPBar(
                    level: level, progress: category.progress(level: level, xp: xp), xp: xp,
                    next: category.nextThreshold(level: level), tint: CategoryColor.color(for: category.key))
            }
        }
        .padding(.vertical, 4)
    }
}

/// One category: producers, stations, equipment to craft.
struct CategoryScreen: View {
    let category: String
    let runner: ActionRunner
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @State private var recipeStation: Int64?

    var body: some View {
        List {
            if let error = runner.error {
                ErrorBanner(error).listRowSeparator(.hidden)
            }
            if let snap = store.snapshot {
                let producers = SkillsLogic.producers(category: category, snapshot: snap, content: content)
                if !producers.isEmpty {
                    Section("Producers") {
                        ForEach(producers, id: \.0.id) { inst, def in
                            ProducerRow(instance: inst, producer: def, snapshot: snap, runner: runner)
                        }
                    }
                }
                let stations = SkillsLogic.stations(category: category, snapshot: snap, content: content)
                if !stations.isEmpty {
                    Section("Stations") {
                        ForEach(stations, id: \.id) { inst in
                            StationRow(instance: inst, snapshot: snap, runner: runner) { recipeStation = inst.id }
                        }
                    }
                }
                let gear = SkillsLogic.craftable(category: category, snapshot: snap, content: content)
                if !gear.isEmpty {
                    Section("Craft equipment") {
                        ForEach(gear) { def in
                            EquipmentCraftRow(def: def, snapshot: snap, runner: runner)
                        }
                    }
                }
                if producers.isEmpty && stations.isEmpty && gear.isEmpty {
                    EmptyState("Nothing here yet", systemImage: "hammer", message: "Craft equipment in other skills to unlock this one.")
                }
            }
        }
        .navigationTitle(Text(verbatim: content.name(category)))
        .refreshable { await store.sync() }
        .sheet(item: Binding(get: { recipeStation.map(StationID.init) }, set: { recipeStation = $0?.id })) { s in
            RecipeSheet(station: s.id, runner: runner)
        }
    }
}

private struct StationID: Identifiable {
    let id: Int64
}

/// Time left until a server timestamp, as a ticking countdown (`Text(_:style: .timer)`, no
/// polling). The app only knows when things end, not when they started, so no bar.
struct Countdown: View {
    let label: LocalizedStringKey
    let end: Date
    let skew: TimeInterval
    let systemImage: String

    var body: some View {
        // Server time → this device's clock.
        let local = end.addingTimeInterval(-skew)
        Label {
            HStack(spacing: 4) {
                Text(label)
                Text(local, style: .timer).monospacedDigit()
            }
        } icon: {
            Image(systemName: systemImage)
        }
        .font(.caption)
        .foregroundStyle(Palette.textSecondary)
        .accessibilityElement(children: .combine)
    }
}

struct ReadyOverlay: View {
    let instance: InstanceView
    let snapshot: PlayerSnapshot

    var body: some View {
        if instance.readyAt > snapshot.serverNow() {
            Countdown(label: "Being crafted", end: instance.readyAt, skew: snapshot.clockSkew, systemImage: "hammer")
        }
    }
}

struct ProducerRow: View {
    let instance: InstanceView
    let producer: ProducerDef
    let snapshot: PlayerSnapshot
    let runner: ActionRunner
    @Environment(ContentStore.self) private var content

    var body: some View {
        let busy = runner.isBusy("enable.\(instance.id)")
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 12) {
                PixelIcon(key: instance.key, size: 40)
                VStack(alignment: .leading) {
                    Text(verbatim: content.name(instance.key)).font(.headline)
                    Text("Tier \(instance.tier)").font(.caption).foregroundStyle(Palette.textSecondary)
                }
                Spacer()
                Toggle(isOn: Binding(
                    get: { instance.enabled },
                    set: { on in Task { await runner.run("enable.\(instance.id)") { try await $0.setEnabled(instance: instance.id, enabled: on) } } }
                )) {
                    Text("Running")
                }
                .labelsHidden()
                .disabled(busy)
                .accessibilityLabel(Text("Run \(content.name(instance.key))"))
                .accessibilityIdentifier("producer.toggle.\(instance.key)")
                .tutorialHighlight("produce_items", subjects: producer.outputs.map(\.item))
            }
            ReadyOverlay(instance: instance, snapshot: snapshot)
            // Modifiers can change the tick length, so only the next roll's time is certain.
            if instance.enabled, let next = instance.nextTickAt, next > snapshot.serverNow() {
                Countdown(label: "Next roll", end: next, skew: snapshot.clockSkew, systemImage: "timer")
            }
            ForEach(producer.outputs, id: \.item) { o in
                HStack(spacing: 8) {
                    PixelIcon(key: o.item, size: 24)
                    Text(verbatim: content.name(o.item)).font(.callout)
                    Spacer()
                    Text(verbatim: "\(o.qty) × \(Format.percent(o.chance))").font(.caption.monospacedDigit())
                    Text(verbatim: Format.number(snapshot.qty(o.item), compact: true))
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(producer.storageCap.map { snapshot.qty(o.item) >= $0 } == true ? Palette.warning : Palette.textSecondary)
                }
                .accessibilityElement(children: .combine)
            }
            if let cap = producer.storageCap {
                Text("Stops at \(Format.number(cap)) of each item").font(.caption2).foregroundStyle(Palette.textSecondary)
            }
        }
        .padding(.vertical, 4)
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
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 12) {
                PixelIcon(key: instance.key, size: 40)
                VStack(alignment: .leading) {
                    Text(verbatim: content.name(instance.key)).font(.headline)
                    Text("Tier \(instance.tier) · queue \(instance.queue.count)/\(slots)")
                        .font(.caption).foregroundStyle(Palette.textSecondary)
                }
                Spacer()
                Button(action: onAdd) {
                    Label("Add job", systemImage: "plus.circle.fill").labelStyle(.iconOnly).font(.title2)
                }
                .frame(minWidth: 44, minHeight: 44)
                .disabled(instance.queue.count >= slots || instance.readyAt > snapshot.serverNow())
                .accessibilityLabel(Text("Add a job to \(content.name(instance.key))"))
                .accessibilityIdentifier("station.add.\(instance.key)")
                .tutorialHighlight("craft_items", subjects: content.recipes.filter { $0.station == instance.key }.flatMap { $0.outputs.entries.map(\.key) })
            }
            ReadyOverlay(instance: instance, snapshot: snapshot)
            ForEach(Array(instance.queue.enumerated()), id: \.element.id) { index, job in
                JobRow(station: instance.id, job: job, isHead: index == 0, snapshot: snapshot, runner: runner)
            }
        }
        .padding(.vertical, 4)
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
        HStack(spacing: 8) {
            PixelIcon(key: output, size: 28)
            VStack(alignment: .leading, spacing: 2) {
                Text("\(content.name(output)) \(job.done)/\(job.count)").font(.callout)
                if isHead {
                    TimedProgressBar(start: job.unitStartedAt, end: job.unitEndsAt, skew: snapshot.clockSkew)
                } else {
                    Text("Waiting").font(.caption).foregroundStyle(Palette.textSecondary)
                }
            }
            Button(role: .destructive) {
                Task { await runner.run("cancel.\(job.id)") { try await $0.cancelJob(station: station, job: job.id) } }
            } label: {
                Image(systemName: "xmark.circle")
            }
            .buttonStyle(.borderless)
            .frame(minWidth: 44, minHeight: 44)
            .disabled(runner.isBusy("cancel.\(job.id)"))
            .accessibilityLabel(Text("Cancel \(content.name(output)); unmade units are refunded"))
        }
    }
}

struct EquipmentCraftRow: View {
    let def: EquipmentDef
    let snapshot: PlayerSnapshot
    let runner: ActionRunner
    @Environment(ContentStore.self) private var content

    var body: some View {
        let owned = snapshot.instances(of: def.key).count
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 12) {
                PixelIcon(key: def.key, size: 40)
                VStack(alignment: .leading) {
                    Text(verbatim: def.name).font(.headline)
                    Text("Owned \(owned)/\(def.maxInstances)").font(.caption).foregroundStyle(Palette.textSecondary)
                }
            }
            ForEach(SkillsLogic.craftOptions(def, snapshot: snapshot)) { option in
                CraftOptionView(option: option, snapshot: snapshot, runner: runner)
            }
        }
        .padding(.vertical, 4)
    }
}

struct CraftOptionView: View {
    let option: SkillsLogic.CraftOption
    let snapshot: PlayerSnapshot
    let runner: ActionRunner
    @Environment(ContentStore.self) private var content

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(option.instance == nil ? "Craft (tier \(option.tier))" : "Upgrade to tier \(option.tier)")
                .font(.subheadline.weight(.semibold))
            CostView(
                SkillsLogic.costLines(option.cost.inputs, snapshot: snapshot),
                gold: option.cost.gold > 0 ? (option.cost.gold, snapshot.gold) : nil)
            ForEach(Array(option.blockers.enumerated()), id: \.offset) { _, b in
                BlockerText(blocker: b)
            }
            Button {
                Task {
                    await runner.run("craft.\(option.id)") {
                        try await $0.craftEquipment(key: option.equipment, tier: option.tier, instance: option.instance)
                    }
                }
            } label: {
                Label(
                    option.instance == nil ? "Craft · \(Format.duration(TimeInterval(option.cost.seconds)))" : "Upgrade · \(Format.duration(TimeInterval(option.cost.seconds)))",
                    systemImage: "hammer.fill")
                    .frame(maxWidth: .infinity, minHeight: 36)
            }
            .buttonStyle(.borderedProminent)
            .disabled(!option.isAvailable || runner.isBusy("craft.\(option.id)"))
            .accessibilityIdentifier("craft.\(option.equipment).\(option.tier)")
            .tutorialHighlight("craft_items", subjects: [option.equipment])
        }
    }
}

struct BlockerText: View {
    let blocker: SkillsLogic.Blocker
    @Environment(ContentStore.self) private var content

    var body: some View {
        Group {
            switch blocker {
            case .level(let c, let n): Text("Needs \(content.name(c)) level \(n)")
            case .stationTier(let n): Text("Needs a tier \(n) station")
            case .missingInputs: Text("Not enough materials")
            case .notEnoughGold: Text("Not enough gold")
            }
        }
        .font(.caption)
        .foregroundStyle(Palette.warning)
    }
}

/// Choose a recipe and a count for a station (inputs are taken when queued).
struct RecipeSheet: View {
    let station: Int64
    let runner: ActionRunner
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @Environment(\.dismiss) private var dismiss
    @State private var selected: String?
    @State private var count: Int64 = 1

    var body: some View {
        NavigationStack {
            Form {
                if let snap = store.snapshot, let inst = snap.instance(station) {
                    let recipes = content.recipes.filter { $0.station == inst.key }
                    if recipes.isEmpty {
                        EmptyState("No recipes", systemImage: "list.bullet")
                    }
                    Section("Recipes") {
                        ForEach(recipes) { r in
                            let blockers = SkillsLogic.recipeBlockers(r, stationTier: Int(inst.tier), snapshot: snap)
                            Button {
                                selected = r.key
                                count = min(max(count, 1), max(SkillsLogic.maxCount(r, snapshot: snap), 1))
                            } label: {
                                HStack(spacing: 12) {
                                    PixelIcon(key: r.outputs.entries.first?.key ?? r.key, size: 32)
                                    VStack(alignment: .leading) {
                                        Text(verbatim: r.name).foregroundStyle(Palette.textPrimary)
                                        Text(blockers.isEmpty ? "Can craft" : "Can't craft yet")
                                            .font(.caption)
                                            .foregroundStyle(blockers.isEmpty ? Palette.success : Palette.textSecondary)
                                    }
                                    Spacer()
                                    if selected == r.key { Image(systemName: "checkmark").foregroundStyle(Palette.accent) }
                                }
                            }
                            .accessibilityIdentifier("recipe.\(r.key)")
                            .accessibilityAddTraits(selected == r.key ? .isSelected : [])
                        }
                    }
                    if let key = selected, let r = content.recipe(key) {
                        let blockers = SkillsLogic.recipeBlockers(r, stationTier: Int(inst.tier), snapshot: snap)
                        let most = SkillsLogic.maxCount(r, snapshot: snap)
                        Section {
                            Stepper(value: $count, in: 1...max(most, 1)) {
                                Text("Count: \(count)")
                            }
                            .accessibilityIdentifier("recipe.count")
                            CostView(SkillsLogic.costLines(r.inputs, times: count, snapshot: snap))
                            Text("Takes \(Format.duration(TimeInterval(r.seconds * count)))").font(.caption)
                            ForEach(Array(blockers.enumerated()), id: \.offset) { _, b in BlockerText(blocker: b) }
                        }
                    }
                    if let error = runner.error { ErrorBanner(error) }
                }
            }
            .navigationTitle(Text("New job"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close") { dismiss() }
                }
                // In the bar, so it's reachable at any sheet height.
                ToolbarItem(placement: .confirmationAction) {
                    Button("Queue") { Task { await queue() } }
                        .disabled(!canQueue)
                        .accessibilityIdentifier("recipe.queue")
                }
            }
        }
        .presentationDetents([.medium, .large])
    }

    private var canQueue: Bool {
        guard let key = selected, let r = content.recipe(key), let snap = store.snapshot,
              let inst = snap.instance(station), !runner.isBusy("queue.\(station)")
        else { return false }
        return SkillsLogic.recipeBlockers(r, stationTier: Int(inst.tier), snapshot: snap).isEmpty
            && SkillsLogic.maxCount(r, snapshot: snap) >= count
    }

    private func queue() async {
        guard let key = selected else { return }
        if await runner.run("queue.\(station)", { try await $0.queueJob(station: station, recipe: key, count: count) }) != nil {
            dismiss()
        }
    }
}
