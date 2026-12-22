import DesignSystem
import GameContent
import GameState
import SwiftUI

/// Quests by group (D31): open ones with goal progress and claim, then the claimed ones.
@MainActor
public enum QuestsLogic {
    public struct Section: Identifiable {
        public let group: QuestGroupDef
        public let open: [OpenQuestView]
        public let claimed: [String]
        public var id: String { group.key }
    }

    public static func sections(_ snapshot: PlayerSnapshot, content: ContentStore) -> [Section] {
        let claimed = snapshot.claimedQuests
        return content.questGroups.compactMap { g in
            let open = snapshot.openQuests
                .filter { content.quest($0.key)?.group == g.key }
                .sorted { ($0.ready ? 0 : 1, $0.unlockedAt, $0.key) < ($1.ready ? 0 : 1, $1.unlockedAt, $1.key) }
            let done = content.quests.filter { $0.group == g.key && claimed.contains($0.key) }.map(\.key).sorted()
            return open.isEmpty && done.isEmpty ? nil : Section(group: g, open: open, claimed: done)
        }
    }

    public static func readyCount(_ snapshot: PlayerSnapshot) -> Int {
        snapshot.openQuests.filter(\.ready).count
    }
}

public struct QuestsView: View {
    let runner: ActionRunner
    let onDone: () -> Void
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content

    public init(runner: ActionRunner, onDone: @escaping () -> Void) {
        self.runner = runner
        self.onDone = onDone
    }

    public var body: some View {
        GameScreen(Text("Quests")) {
            if let snap = store.snapshot { Purse(snap.gold) }
            Button("Done", action: onDone).buttonStyle(.game())
        } content: {
            if let error = runner.error { ErrorBanner(error) }
            if let snap = store.snapshot {
                let sections = QuestsLogic.sections(snap, content: content)
                if sections.isEmpty {
                    EmptyState("No quests", glyph: .quest, message: "New quests open as you level up.")
                }
                ForEach(sections) { s in
                    VStack(alignment: .leading, spacing: 6) {
                        SectionPlate(text: Text(verbatim: s.group.name))
                        if !s.group.description.isEmpty {
                            Text(verbatim: s.group.description).font(.game(.callout)).foregroundStyle(Palette.textSecondary)
                        }
                    }
                    ForEach(s.open, id: \.key) { q in
                        if let def = content.quest(q.key) { QuestEntry(quest: q, def: def, runner: runner) }
                    }
                    if !s.claimed.isEmpty { ClaimedQuests(keys: s.claimed) }
                }
            } else {
                LoadingRows()
            }
        }
        .refreshable { await store.sync() }
    }
}

private struct QuestEntry: View {
    let quest: OpenQuestView
    let def: QuestDef
    let runner: ActionRunner
    @Environment(ContentStore.self) private var content
    @Environment(Juice.self) private var juice: Juice?
    @State private var center = CGPoint.zero

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            QuestCard(
                title: def.name, text: def.text,
                goals: zip(def.objectives, quest.goals).enumerated().map { i, p in
                    QuestCard.Goal(id: i, label: QuestText.label(p.0, content: content), current: p.1.current, target: p.1.target)
                },
                ready: quest.ready, isClaiming: runner.isBusy("claim.\(quest.key)")
            ) {
                let from = center
                Task {
                    if await runner.run("claim.\(quest.key)", { try await $0.claimQuest(key: quest.key) }) != nil {
                        juice?.payOut(from: from)
                    }
                }
            }
            .tracksCenter($center)
            let rewards = QuestText.rewards(def, content: content)
            if !rewards.isEmpty {
                Text("Rewards: \(rewards.formatted(.list(type: .and)))")
                    .font(.game(.caption)).foregroundStyle(Palette.textSecondary)
                    .padding(.horizontal, 6)
            }
        }
    }
}

/// Finished quests, folded away.
private struct ClaimedQuests: View {
    let keys: [String]
    @Environment(ContentStore.self) private var content
    @State private var open = false

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Button { open.toggle() } label: {
                HStack {
                    Text("Completed (\(keys.count))").font(Typography.display(15, relativeTo: .subheadline))
                    Spacer(minLength: 0)
                    GlyphIcon(open ? .up : .down, size: 16)
                }
                .frame(minHeight: 30)
            }
            .buttonStyle(.card)
            .accessibilityValue(open ? Text("Expanded") : Text("Collapsed"))
            if open {
                ForEach(keys, id: \.self) { key in
                    GlyphLabel(text: Text(verbatim: content.name(key)), .check, size: 18).font(.game(.callout))
                }
            }
        }
        .panel(.well, padding: 10)
    }
}
