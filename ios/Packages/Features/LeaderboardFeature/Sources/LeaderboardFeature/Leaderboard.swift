import APIClient
import Core
import DesignSystem
import Observation
import SwiftUI

public typealias LeaderboardEntry = Components.Schemas.Entry
public typealias MyRank = Components.Schemas.MyRank

/// `GET /v1/leaderboard` (cursor pages) and `GET /v1/leaderboard/me`.
public protocol LeaderboardService: Sendable {
    func page(cursor: String?) async throws -> (entries: [LeaderboardEntry], next: String?)
    func me() async throws -> MyRank
}

@MainActor
@Observable
public final class LeaderboardModel {
    public private(set) var entries: [LeaderboardEntry] = []
    public private(set) var me: MyRank?
    public private(set) var error: String?
    public private(set) var isLoading = false
    public private(set) var loaded = false
    @ObservationIgnored private var next: String?
    @ObservationIgnored private let service: any LeaderboardService
    /// Local time of the last successful load.
    @ObservationIgnored private(set) var loadedAt: Date?
    /// The leaderboard is on screen.
    @ObservationIgnored private(set) var isVisible = false
    /// Local time "my rank" was last fetched.
    @ObservationIgnored private var meLoadedAt: Date?
    /// Entries in the first page (the server's default limit).
    @ObservationIgnored private var pageSize = 50

    /// The server caches the first page this long, so refreshing sooner shows nothing new.
    public static let maxAge: TimeInterval = 30

    public init(service: any LeaderboardService) {
        self.service = service
    }

    public var hasMore: Bool { next != nil }

    public func refresh() async {
        isLoading = true
        defer { isLoading = false }
        do {
            async let page = service.page(cursor: nil)
            async let mine = service.me()
            let (p, m) = try await (page, mine)
            entries = p.entries
            next = p.next
            me = m
            error = nil
            loaded = true
            loadedAt = Date()
            meLoadedAt = loadedAt
            pageSize = max(p.entries.count, 1)
        } catch {
            self.error = AppError(error).shown ?? self.error
        }
    }

    /// Refreshes when the last load is older than `maxAge` (or never happened).
    public func refreshIfStale(now: Date = Date()) async {
        if let at = loadedAt, now.timeIntervalSince(at) < Self.maxAge { return }
        await refresh()
    }

    public func setVisible(_ on: Bool) {
        isVisible = on
    }

    /// The player's rank changed (XP, level): while the board is on screen, update "my rank"
    /// (exact on the server) at most every `maxAge`, and the list only when just its first page
    /// is loaded, so a scrolled board never jumps back to the top.
    public func rankChanged(now: Date = Date()) async {
        guard isVisible else { return }
        if let at = meLoadedAt, now.timeIntervalSince(at) < Self.maxAge { return }
        if entries.count > pageSize {
            meLoadedAt = now
            if let m = try? await service.me() { me = m }
        } else {
            await refresh()
        }
    }

    /// Sign-out.
    public func reset() {
        entries = []
        me = nil
        error = nil
        loaded = false
        loadedAt = nil
        meLoadedAt = nil
        next = nil
    }

    public func loadMore() async {
        guard let cursor = next, !isLoading else { return }
        isLoading = true
        defer { isLoading = false }
        do {
            let p = try await service.page(cursor: cursor)
            // Pages are stable (ordered by user id last), but skip repeats if ranks moved.
            let seen = Set(entries.map(\.userId))
            entries += p.entries.filter { !seen.contains($0.userId) }
            next = p.next
        } catch {
            self.error = AppError(error).shown ?? self.error
        }
    }
}

public struct LeaderboardView: View {
    let model: LeaderboardModel
    let myUserID: String?

    public init(model: LeaderboardModel, myUserID: String?) {
        self.model = model
        self.myUserID = myUserID
    }

    public var body: some View {
        GameScroll(spacing: 10) {
            if let e = model.error { ErrorBanner(e) }
            if let me = model.me {
                HStack(spacing: 12) {
                    GlyphIcon(.trophy, size: 32)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: "#\(me.rank)").font(.digits(.title2)).foregroundStyle(Palette.energy)
                        Text("of \(Format.number(me.players)) players").font(.game(.caption)).foregroundStyle(Palette.textSecondary)
                    }
                    Spacer(minLength: 0)
                    Text("Level \(me.totalLevel)").font(.digits(.callout))
                }
                .panel(.lit)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("leaderboard.me")
            }
            SectionPlate("Top players")
            if !model.loaded && model.error == nil { LoadingRows() }
            ForEach(model.entries, id: \.userId) { e in
                let mine = e.userId.lowercased() == myUserID?.lowercased()
                HStack(spacing: 12) {
                    Text(verbatim: "\(e.rank)")
                        .font(.digits(e.rank <= 3 ? .title3 : .callout))
                        .foregroundStyle(e.rank <= 3 ? Palette.energy : Palette.textSecondary)
                        .frame(minWidth: 40, minHeight: 36)
                        .plate(e.rank <= 3 ? .iron : .well)
                    Text(verbatim: e.username)
                        .font(Typography.display(16, relativeTo: .headline))
                        .foregroundStyle(mine ? Palette.accentLight : Palette.textPrimary)
                    Spacer(minLength: 0)
                    VStack(alignment: .trailing) {
                        Text("Level \(e.totalLevel)").font(.digits(.callout))
                        Text("\(Format.number(e.totalXp, compact: true)) XP").font(.game(.caption)).foregroundStyle(Palette.textSecondary)
                    }
                }
                .panel(padding: 8)
                .accessibilityElement(children: .combine)
                .task {
                    if e.userId == model.entries.last?.userId { await model.loadMore() }
                }
            }
            if model.hasMore {
                WorkingDots(color: Palette.accent).frame(maxWidth: .infinity)
            }
        }
        // Every time it appears: stale after `maxAge` (the server's cache window).
        .task { await model.refreshIfStale() }
        .onAppear { model.setVisible(true) }
        .onDisappear { model.setVisible(false) }
        .pullToRefresh { await model.refresh() }
    }
}
