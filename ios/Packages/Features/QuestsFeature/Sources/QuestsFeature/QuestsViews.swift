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
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content

    public init(runner: ActionRunner) {
        self.runner = runner
    }

    public var body: some View {
        List {
            if let error = runner.error { ErrorBanner(error) }
            if let snap = store.snapshot {
                let sections = QuestsLogic.sections(snap, content: content)
                if sections.isEmpty {
                    EmptyState("No quests", systemImage: "scroll", message: "New quests open as you level up.")
                }
                ForEach(sections) { s in
                    Section {
                        ForEach(s.open, id: \.key) { q in
                            if let def = content.quest(q.key) {
                                VStack(alignment: .leading, spacing: 6) {
                                    QuestCard(
                                        title: def.name, text: def.text,
                                        goals: zip(def.objectives, q.goals).enumerated().map { i, p in
                                            QuestCard.Goal(id: i, label: QuestText.label(p.0, content: content), current: p.1.current, target: p.1.target)
                                        },
                                        ready: q.ready, isClaiming: runner.isBusy("claim.\(q.key)")
                                    ) {
                                        Task { await runner.run("claim.\(q.key)") { try await $0.claimQuest(key: q.key) } }
                                    }
                                    let rewards = QuestText.rewards(def, content: content)
                                    if !rewards.isEmpty {
                                        Text("Rewards: \(rewards.formatted(.list(type: .and)))")
                                            .font(.caption).foregroundStyle(Palette.textSecondary)
                                    }
                                }
                                .listRowInsets(EdgeInsets(top: 6, leading: 12, bottom: 6, trailing: 12))
                                .listRowBackground(Color.clear)
                            }
                        }
                        if !s.claimed.isEmpty {
                            DisclosureGroup {
                                ForEach(s.claimed, id: \.self) { key in
                                    Label { Text(verbatim: content.name(key)) } icon: {
                                        Image(systemName: "checkmark.seal.fill").foregroundStyle(Palette.success)
                                    }
                                }
                            } label: {
                                Text("Completed (\(s.claimed.count))")
                            }
                        }
                    } header: {
                        VStack(alignment: .leading) {
                            Text(verbatim: s.group.name)
                            if !s.group.description.isEmpty {
                                Text(verbatim: s.group.description).font(.caption).textCase(nil)
                            }
                        }
                    }
                }
            } else {
                LoadingRows()
            }
        }
        .navigationTitle(Text("Quests"))
        .refreshable { await store.sync() }
    }
}
