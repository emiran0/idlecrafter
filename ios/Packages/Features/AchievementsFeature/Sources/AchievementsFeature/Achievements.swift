import APIClient
import Core
import DesignSystem
import GameContent
import GameState
import Observation
import SwiftUI

public typealias AchievementView = Components.Schemas.AchievementView

/// `GET /v1/achievements`.
public protocol AchievementsService: Sendable {
    func list() async throws -> [AchievementView]
}

@MainActor
@Observable
public final class AchievementsModel {
    public private(set) var achievements: [AchievementView]?
    public private(set) var error: String?
    @ObservationIgnored private let service: any AchievementsService

    public init(service: any AchievementsService) {
        self.service = service
    }

    public func load() async {
        do {
            achievements = try await service.list()
            error = nil
        } catch {
            self.error = AppError(error).shown ?? self.error
        }
    }

    /// By category (content order), each sorted by progress to the next tier, closest first.
    public func grouped(content: ContentStore) -> [(category: String, items: [AchievementView])] {
        let order = content.categories.map(\.key)
        let groups = Dictionary(grouping: achievements ?? [], by: \.category)
        return groups.keys
            .sorted { (order.firstIndex(of: $0) ?? .max, $0) < (order.firstIndex(of: $1) ?? .max, $1) }
            .map { ($0, (groups[$0] ?? []).sorted { (Self.progress($0), $0.key) > (Self.progress($1), $1.key) }) }
    }

    /// Progress from the last tier reached to the next one, 0…1 (1 when all are done).
    public static func progress(_ a: AchievementView) -> Double {
        guard let next = a.nextAt else { return 1 }
        let reached = Int(a.tiersReached)
        let floor = reached > 0 && reached <= a.tiers.count ? a.tiers[reached - 1].at : 0
        guard next > floor else { return 1 }
        return min(max(Double(a.value - floor) / Double(next - floor), 0), 1)
    }
}

public struct AchievementsView: View {
    let model: AchievementsModel
    @Environment(ContentStore.self) private var content
    @Environment(GameStore.self) private var store

    public init(model: AchievementsModel) {
        self.model = model
    }

    public var body: some View {
        GameScreen(Text("Achievements"), back: true) {
            if let e = model.error { ErrorBanner(e) }
            if model.achievements == nil && model.error == nil { LoadingRows() }
            if model.achievements?.isEmpty == true {
                EmptyState("No achievements", glyph: .trophy)
            }
            ForEach(model.grouped(content: content), id: \.category) { group in
                GameSection(text: Text(verbatim: content.name(group.category))) {
                    ForEach(group.items, id: \.key) { a in
                        if a.key != group.items.first?.key { Groove() }
                        AchievementRow(achievement: a)
                    }
                }
            }
        }
        .task { await model.load() }
        .pullToRefresh { await model.load() }
        .onChange(of: store.snapshot?.achievementTiers) { _, _ in Task { await model.load() } }
    }
}

struct AchievementRow: View {
    let achievement: AchievementView
    @Environment(ContentStore.self) private var content

    var body: some View {
        let a = achievement
        let def = content.achievement(a.key)
        HStack(spacing: 12) {
            PixelIcon(key: content.iconKey(a.key), size: 44)
                .saturation(a.tiersReached > 0 ? 1 : 0)
                .padding(5)
                .plate(.well)
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text(verbatim: def?.name ?? a.key).font(Typography.display(16, relativeTo: .headline))
                    Spacer()
                    HStack(spacing: 2) {
                        ForEach(0..<a.tiers.count, id: \.self) { i in
                            GlyphIcon(.star, size: 16)
                                .saturation(i < Int(a.tiersReached) ? 1 : 0)
                                .opacity(i < Int(a.tiersReached) ? 1 : 0.4)
                        }
                    }
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(Text("\(a.tiersReached) of \(a.tiers.count) tiers"))
                }
                if let d = def?.description, !d.isEmpty {
                    Text(verbatim: d).font(.game(.caption)).foregroundStyle(Palette.textSecondary)
                }
                if let next = a.nextAt {
                    ProgressBar(value: AchievementsModel.progress(a), tint: CategoryColor.color(for: a.category))
                    let xp = a.tiers.indices.contains(Int(a.tiersReached)) ? a.tiers[Int(a.tiersReached)].xp : 0
                    Text("\(Format.number(a.value, compact: true)) / \(Format.number(next, compact: true)) · +\(xp) \(content.name(a.category)) XP")
                        .font(.digits(.caption)).foregroundStyle(Palette.textSecondary)
                } else {
                    Text("All tiers reached").font(.game(.caption)).foregroundStyle(Palette.success)
                }
            }
        }
        .accessibilityElement(children: .combine)
    }
}
