import AchievementsFeature
import AuthFeature
import ChatFeature
import CombatFeature
import Core
import DesignSystem
import EncyclopediaFeature
import FriendsFeature
import GameContent
import GameState
import HomeFeature
import InventoryFeature
import LeaderboardFeature
import MarketFeature
import ProfileFeature
import QuestsFeature
import SkillsFeature
import SwiftUI

/// Tabs (DESIGN_UI §4).
enum AppTab: Hashable {
    case home, skills, combat, market, social
}

/// Sheets the app opens on behalf of features (cross-feature routes, IOS §2).
enum AppSheet: Identifiable {
    case quests
    case inventory
    case profile
    case item(String)
    case info(String)
    case verifyEmail(VerifyEmailModel)

    var id: String {
        switch self {
        case .quests: "quests"
        case .inventory: "inventory"
        case .profile: "profile"
        case .item(let k): "item.\(k)"
        case .info(let k): "info.\(k)"
        case .verifyEmail: "verify"
        }
    }

    var detents: Set<PresentationDetent> {
        if case .item = self { [.medium, .large] } else { [.large] }
    }
}

/// The signed-in app: five tabs, the sheets features ask for, and the plaques for big moments.
struct MainTabView: View {
    let app: AppDependencies
    @State private var tab: AppTab = .home
    @State private var sheet: AppSheet?
    /// Opened once the current sheet has finished dismissing (one sheet at a time).
    @State private var nextSheet: AppSheet?
    @State private var nextDraft: ListingDraft?
    @State private var offeredVerify = false
    /// The skill page a tap on Home asked for.
    @State private var requestedSkill: String?

    /// Second taps on each tab, so its stack goes back to the root.
    @State private var taps: [AppTab: Int] = [:]
    @State private var typing = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        VStack(spacing: 0) {
            TabView(selection: $tab) {
                tabContent(.home) {
                    HomeView(
                        runner: app.runner,
                        routes: HomeRoutes(
                            openQuests: { sheet = .quests },
                            openInventory: { sheet = .inventory },
                            openSkills: { tab = .skills },
                            openSkill: { key in
                                requestedSkill = key
                                tab = .skills
                            }),
                        toolbar: AnyView(profileButton))
                }
                tabContent(.skills) { SkillsView(runner: app.runner, requested: $requestedSkill) { sheet = .item($0) } }
                tabContent(.combat) { CombatView(model: app.combat) }
                tabContent(.market) { MarketView(model: app.market, myUserID: app.userID, onVerifyEmail: openVerify) }
                tabContent(.social) { SocialView(app: app, onVerifyEmail: openVerify) }
            }
            // Home shows the quest itself, and a replay deserves the whole screen.
            if tab == .skills || (tab == .combat && !app.combat.isReplaying), !typing {
                TutorialNote(fights: tab == .combat).padding(.horizontal, 10).padding(.bottom, 6)
            }
            // The keyboard needs the room more than the tabs do.
            if !typing {
                GameTabBar(
                    [
                        GameTab(.home, "Home", .home, badge: questBadge, identifier: "tab.home"),
                        GameTab(.skills, "Skills", .skills, identifier: "tab.skills"),
                        GameTab(.combat, "Combat", .combat, identifier: "tab.combat"),
                        GameTab(.market, "Market", .market, identifier: "tab.market"),
                        GameTab(.social, "Social", .social, identifier: "tab.social"),
                    ], selection: tab
                ) { t in
                    if t == tab { taps[t, default: 0] += 1 } else { tab = t }
                }
                .environment(\.quietTaps, tab == .home)
            }
        }
        .background { PlankWall() }
        .task {
            for await _ in NotificationCenter.default.notifications(named: UIResponder.keyboardWillShowNotification).map({ _ in () }) { typing = true }
        }
        .task {
            for await _ in NotificationCenter.default.notifications(named: UIResponder.keyboardWillHideNotification).map({ _ in () }) { typing = false }
        }
        .overlay(alignment: .top) { plaque }
        .animation(reduceMotion ? .easeOut(duration: 0.2) : .spring(duration: 0.45, bounce: 0.35), value: shownMoment)
        .sheet(item: $sheet, onDismiss: sheetDismissed) { s in
            sheetView(s).gameSheet(s.detents)
        }
        .task { await offerVerificationOnce() }
    }

    private func tabContent(_ t: AppTab, @ViewBuilder _ content: () -> some View) -> some TabContent<AppTab> {
        let view = content()
        return Tab(value: t) {
            view
                .toolbar(.hidden, for: .tabBar)
                .environment(\.tabTaps, taps[t] ?? 0)
        }
    }

    /// Big moments wait for a replay to end and for sheets to close.
    private var shownMoment: Moment? {
        app.combat.isReplaying || sheet != nil || OpenSheets.shared.count > 0 ? nil : app.moments.first
    }

    @ViewBuilder
    private var plaque: some View {
        if let m = shownMoment {
            Button {
                app.dismiss(m)
                if m.quest != nil { sheet = .quests }
            } label: {
                PlaqueView(title: m.title, detail: m.detail, icon: m.icon)
            }
            .buttonStyle(.plain)
            .padding(.top, 8)
            .transition(reduceMotion ? .opacity : .move(edge: .top).combined(with: .opacity))
            .id(m.id)
            .task {
                Feedback.shared.play(m.cue)
                try? await Task.sleep(for: .seconds(4))
                if !Task.isCancelled { app.dismiss(m) }
            }
        }
    }

    private var questBadge: Int {
        app.store.snapshot.map(QuestsLogic.readyCount) ?? 0
    }

    private var profileButton: some View {
        Button { sheet = .profile } label: {
            Avatar(username: app.profile.me?.username ?? "?", size: 34).frame(minWidth: 44, minHeight: 44)
        }
        .buttonStyle(.card)
        .accessibilityLabel(Text("Profile"))
        .accessibilityIdentifier("profile")
    }

    @ViewBuilder
    private func sheetView(_ s: AppSheet) -> some View {
        switch s {
        case .quests:
            QuestsView(runner: app.runner) { sheet = nil }
        case .inventory:
            inventory { sheet = nil }
        case .profile:
            ProfileView(
                model: app.profile,
                actions: ProfileActions(
                    signIn: { try app.signIn($0) },
                    logOut: { await app.logOut(everywhere: $0) },
                    deleted: { app.accountDeleted() },
                    verifyEmail: { openVerify() },
                    achievements: AnyView(AchievementsView(model: app.achievements)),
                    encyclopedia: AnyView(EncyclopediaView()),
                    inventory: AnyView(inventory(onDone: nil))),
                privacyPolicy: app.privacyPolicy)
        case .item(let key):
            ItemSheet(key: key, runner: app.runner, routes: inventoryRoutes)
        case .info(let key):
            EncyclopediaEntryView(key: key)
        case .verifyEmail(let model):
            VerifyEmailView(model: model) { sheet = nil }
        }
    }

    private func inventory(onDone: (() -> Void)?) -> some View {
        InventoryView(runner: app.runner, routes: inventoryRoutes, onDone: onDone)
    }

    private var inventoryRoutes: InventoryRoutes {
        InventoryRoutes(
            listOnMarket: { item, instance in
                nextDraft = ListingDraft(item: item, instance: instance)
                tab = .market
                sheet = nil
            },
            showInfo: { key in replaceSheet(with: .info(key)) })
    }

    private func openVerify() {
        replaceSheet(with: .verifyEmail(VerifyEmailModel(service: app.authService)))
    }

    /// Shows `next` now, or right after the current sheet is gone.
    private func replaceSheet(with next: AppSheet) {
        if sheet == nil {
            sheet = next
        } else {
            nextSheet = next
            sheet = nil
        }
    }

    private func sheetDismissed() {
        Task { await app.profile.load() }
        if let next = nextSheet {
            nextSheet = nil
            sheet = next
        } else if let draft = nextDraft {
            nextDraft = nil
            app.market.draft = draft
        }
    }

    /// New accounts get the verification sheet once per session; it can wait (D22). Unasked,
    /// it never replaces a sheet the player already opened (Profile right after login).
    /// UI tests turn it off (`-uitest-no-verify-offer`): it arrives after a network round
    /// trip, so on a slow machine it can land on top of whatever the test tapped (D45).
    private func offerVerificationOnce() async {
        guard !ProcessInfo.processInfo.arguments.contains("-uitest-no-verify-offer") else { return }
        await app.profile.load()
        guard let me = app.profile.me, !me.emailVerified, !offeredVerify, sheet == nil else { return }
        offeredVerify = true
        sheet = .verifyEmail(VerifyEmailModel(service: app.authService))
    }
}

/// Chat, friends and the leaderboard.
struct SocialView: View {
    let app: AppDependencies
    let onVerifyEmail: () -> Void
    @State private var section = 0

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                NotchedPicker(selection: $section, [.init(0, "Chat"), .init(1, "Friends"), .init(2, "Leaderboard")])
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .frame(maxWidth: 720)
                    .accessibilityIdentifier("social.tabs")
                switch section {
                case 0:
                    ChatView(
                        model: app.chat, myUserID: app.userID, onVerifyEmail: onVerifyEmail,
                        onAddFriend: { [friends = app.friends] name in await friends.request(to: name) })
                case 1: FriendsView(model: app.friends)
                default: LeaderboardView(model: app.leaderboard, myUserID: app.userID)
                }
            }
            .gameChrome(Text("Social")) { EmptyView() } trailing: { EmptyView() }
        }
    }
}
