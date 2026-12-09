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
    case info(String)
    case verifyEmail(VerifyEmailModel)

    var id: String {
        switch self {
        case .quests: "quests"
        case .inventory: "inventory"
        case .profile: "profile"
        case .info(let k): "info.\(k)"
        case .verifyEmail: "verify"
        }
    }
}

/// The signed-in app: five tabs, the sheets features ask for, and event toasts.
struct MainTabView: View {
    let app: AppDependencies
    @State private var tab: AppTab = .home
    @State private var sheet: AppSheet?
    /// Opened once the current sheet has finished dismissing (one sheet at a time).
    @State private var nextSheet: AppSheet?
    @State private var nextDraft: ListingDraft?
    @State private var offeredVerify = false

    var body: some View {
        TabView(selection: $tab) {
            Tab("Home", systemImage: "house.fill", value: AppTab.home) {
                HomeView(
                    runner: app.runner,
                    routes: HomeRoutes(
                        openQuests: { sheet = .quests },
                        openInventory: { sheet = .inventory },
                        openSkills: { tab = .skills }),
                    toolbar: AnyView(profileButton))
            }
            .badge(questBadge)
            Tab("Skills", systemImage: "hammer.fill", value: AppTab.skills) {
                SkillsView(runner: app.runner)
            }
            Tab("Combat", systemImage: "figure.fencing", value: AppTab.combat) {
                CombatView(model: app.combat)
            }
            Tab("Market", systemImage: "storefront.fill", value: AppTab.market) {
                MarketView(model: app.market, onVerifyEmail: openVerify)
            }
            Tab("Social", systemImage: "person.2.fill", value: AppTab.social) {
                SocialView(app: app, onVerifyEmail: openVerify)
            }
        }
        .overlay(alignment: .top) {
            if let toast = app.toast {
                ToastView(toast.text, highlight: toast.tone == .great)
                    .padding(.top, 8)
                    .transition(.move(edge: .top).combined(with: .opacity))
                    .onTapGesture { sheet = .quests }
                    .accessibilityAddTraits(.isButton)
            }
        }
        .animation(.spring, value: app.toast)
        .sheet(item: $sheet, onDismiss: sheetDismissed) { s in
            sheetView(s)
        }
        .task { await offerVerificationOnce() }
    }

    private var questBadge: Int {
        app.store.snapshot.map(QuestsLogic.readyCount) ?? 0
    }

    private var profileButton: some View {
        Button { sheet = .profile } label: {
            Avatar(username: app.profile.me?.username ?? "?", size: 30)
        }
        .accessibilityLabel(Text("Profile"))
        .accessibilityIdentifier("profile")
    }

    @ViewBuilder
    private func sheetView(_ s: AppSheet) -> some View {
        switch s {
        case .quests:
            NavigationStack {
                QuestsView(runner: app.runner)
                    .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { sheet = nil } } }
            }
        case .inventory:
            NavigationStack {
                inventory
                    .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { sheet = nil } } }
            }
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
                    inventory: AnyView(inventory)),
                privacyPolicy: app.privacyPolicy)
        case .info(let key):
            EncyclopediaEntryView(key: key)
        case .verifyEmail(let model):
            VerifyEmailView(model: model) { sheet = nil }
        }
    }

    private var inventory: some View {
        InventoryView(
            runner: app.runner,
            routes: InventoryRoutes(
                listOnMarket: { item, instance in
                    nextDraft = ListingDraft(item: item, instance: instance)
                    tab = .market
                    sheet = nil
                },
                showInfo: { key in replaceSheet(with: .info(key)) }))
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
                Picker("Section", selection: $section) {
                    Text("Chat").tag(0)
                    Text("Friends").tag(1)
                    Text("Leaderboard").tag(2)
                }
                .pickerStyle(.segmented)
                .padding(.horizontal)
                .padding(.bottom, 8)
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
            .navigationTitle(Text("Social"))
            .navigationBarTitleDisplayMode(.inline)
        }
    }
}
