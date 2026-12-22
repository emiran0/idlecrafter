import DesignSystem
import GameContent
import SwiftUI
import TipKit

/// The tutorial step the player is on (DESIGN_UI §5): the first open quest of the
/// lowest-ordered quest group, and its first unmet goal. Driven by objective *kinds*, never by
/// quest keys, so content can change the tutorial freely.
public struct TutorialStep: Sendable, Equatable {
    public let quest: String
    public let title: String
    public let text: String
    /// Objective kind (`craft_items`, `produce_items`, `sell_items`, `use_items`,
    /// `clear_biome`, …), or `claim` when every goal is met.
    public let kind: String
    /// What the goal is about (an item, equipment, biome…), when it names one.
    public let subject: String?

    public static let claim = "claim"
    var isFight: Bool { ["clear_biome", "defeat_monsters"].contains(kind) }
}

public enum TutorialGuide {
    @MainActor
    public static func step(snapshot: PlayerSnapshot?, content: ContentStore) -> TutorialStep? {
        guard let snapshot, let group = content.questGroups.first else { return nil }
        let open = snapshot.openQuests
            .filter { content.quest($0.key)?.group == group.key }
            .sorted { ($0.unlockedAt, $0.key) < ($1.unlockedAt, $1.key) }
        guard let q = open.first, let def = content.quest(q.key) else { return nil }
        if q.ready {
            return TutorialStep(quest: q.key, title: def.name, text: def.text, kind: TutorialStep.claim, subject: nil)
        }
        let index = q.goals.firstIndex { $0.current < $0.target } ?? 0
        let objective = def.objectives.indices.contains(index) ? def.objectives[index] : def.objectives.first
        guard let objective else { return nil }
        return TutorialStep(quest: q.key, title: def.name, text: def.text, kind: objective.kind, subject: objective.subject)
    }
}

/// One tip per tutorial quest step. Its id includes the quest and kind, so closing it hides
/// that step's tip for good and the next step gets a fresh one.
public struct TutorialTip: Tip {
    public let step: TutorialStep

    public init(step: TutorialStep) {
        self.step = step
    }

    public var id: String { "tutorial.\(step.quest).\(step.kind)" }
    public var title: Text { Text(verbatim: step.title) }
    public var message: Text? {
        step.kind == TutorialStep.claim ? Text("Done! Claim your reward to open the next step.") : Text(verbatim: step.text)
    }
}

/// The current step as a note above the tab bar, until the player closes it (TipKit remembers).
public struct TutorialNote: View {
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content

    /// Whether this is the place for fights; other steps are shown elsewhere.
    let fights: Bool

    public init(fights: Bool) {
        self.fights = fights
    }

    public var body: some View {
        if let step = TutorialGuide.step(snapshot: store.snapshot, content: content), step.kind == TutorialStep.claim || step.isFight == fights {
            TipView(TutorialTip(step: step))
                .tipViewStyle(NoteStyle())
                .tipBackground(Color.clear)
                .tipCornerRadius(0)
                .id(step.quest + step.kind)
        }
    }

    private struct NoteStyle: TipViewStyle {
        func makeBody(configuration: Configuration) -> some View {
            HStack(alignment: .top, spacing: 10) {
                GlyphIcon(.quest, size: 26)
                VStack(alignment: .leading, spacing: 2) {
                    configuration.title?.font(Typography.display(15, relativeTo: .subheadline)).foregroundStyle(Palette.accentLight)
                    configuration.message?.font(.game(.callout)).foregroundStyle(Palette.textPrimary)
                }
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
                Button { configuration.tip.invalidate(reason: .tipClosed) } label: {
                    GlyphIcon(.close, size: 14).frame(width: 44, height: 44)
                }
                .buttonStyle(.card)
                .padding(-10)
                .accessibilityLabel(Text("Close"))
            }
            .panel(padding: 12)
            .frame(maxWidth: 720)
            // Shown over other screens: it mustn't push them out of view.
            .dynamicTypeSize(...DynamicTypeSize.accessibility1)
        }
    }
}

/// Outlines a control while the tutorial step is about it, pulsing (Reduce Motion: steady).
public struct TutorialHighlight: ViewModifier {
    let kinds: Set<String>
    let subjects: Set<String>?
    /// The control already does what the step asks (a producer is enabled): no outline, and
    /// the step's note is put away for good.
    let satisfied: Bool
    @Environment(GameStore.self) private var store
    @Environment(ContentStore.self) private var content
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var pulse = false
    /// Tabs keep hidden screens alive; only what's on screen may be marked.
    @State private var onScreen = false

    public func body(content view: Content) -> some View {
        let step = TutorialGuide.step(snapshot: store.snapshot, content: content)
        let active = onScreen && !satisfied && (step.map { s in
            kinds.contains(s.kind) && (subjects == nil || s.subject.map { subjects?.contains($0) ?? true } ?? true)
        } ?? false)
        view
            .overlay {
                if active {
                    NotchedRect()
                        .stroke(Palette.energy, lineWidth: 3)
                        .padding(-3)
                        .opacity(reduceMotion ? 1 : (pulse ? 0.2 : 1))
                        .animation(reduceMotion ? nil : .easeInOut(duration: 0.8).repeatForever(), value: pulse)
                        .onAppear { pulse = true }
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
            }
            .onAppear { onScreen = true }
            .onDisappear { onScreen = false }
            .task(id: satisfied) {
                guard satisfied, let step, kinds.contains(step.kind) else { return }
                TutorialTip(step: step).invalidate(reason: .actionPerformed)
            }
    }
}

extension View {
    /// Marks the control the tutorial points at for these objective kinds (and, optionally,
    /// only when the step is about one of `subjects`: item, equipment or biome keys).
    public func tutorialHighlight(_ kinds: String..., subjects: [String]? = nil, satisfied: Bool = false) -> some View {
        modifier(TutorialHighlight(kinds: Set(kinds), subjects: subjects.map(Set.init), satisfied: satisfied))
    }
}
