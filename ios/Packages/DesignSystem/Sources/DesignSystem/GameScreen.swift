import Observation
import SwiftUI
import UIKit

extension EnvironmentValues {
    /// Goes up when the player taps the tab they are already on (`popsToRoot`).
    @Entry public var tabTaps: Int = 0
}

/// How many `gameSheet`s are up, whoever opened them: plaques wait until none covers them.
@MainActor
@Observable
public final class OpenSheets {
    public static let shared = OpenSheets()
    public fileprivate(set) var count = 0
}

extension View {
    /// Pull to refresh. The work runs in a task of its own: SwiftUI cancels a `refreshable`
    /// when the screen redraws, which the refreshed data itself causes.
    public func pullToRefresh(_ action: @escaping @MainActor @Sendable () async -> Void) -> some View {
        refreshable { await Task { await action() }.value }
    }

    /// Runs `pop` on a second tap of the current tab.
    public func popsToRoot(_ pop: @escaping () -> Void) -> some View {
        modifier(PopsToRoot(pop: pop))
    }

    /// Sheets sit on the workshop wall with square corners.
    public func gameSheet(_ detents: Set<PresentationDetent> = [.large]) -> some View {
        presentationDetents(detents)
            .presentationCornerRadius(4)
            .presentationBackground(Palette.surface)
            .preferredColorScheme(.dark)
            .tint(Palette.accent)
            .onAppear { OpenSheets.shared.count += 1 }
            .onDisappear { OpenSheets.shared.count -= 1 }
    }
}

extension View {
    /// Pins actions under a scrolling screen, on an iron shelf.
    public func bottomShelf(@ViewBuilder _ shelf: () -> some View) -> some View {
        safeAreaInset(edge: .bottom, spacing: 0) {
            shelf()
                .padding(.horizontal, 14)
                .padding(.top, 14)
                .padding(.bottom, 8)
                .frame(maxWidth: 720)
                .frame(maxWidth: .infinity)
                .background {
                    VStack(spacing: 0) {
                        Rectangle().fill(Palette.outline).frame(height: 2)
                        Rectangle().fill(Palette.ironLight).frame(height: 2)
                        Palette.iron
                    }
                    .ignoresSafeArea(edges: .bottom)
                }
        }
    }
}

private struct PopsToRoot: ViewModifier {
    let pop: () -> Void
    @Environment(\.tabTaps) private var taps

    func body(content: Content) -> some View {
        content.onChange(of: taps) { _, _ in pop() }
    }
}

/// The scrolling column of a screen: one width on every device.
public struct GameScroll<Content: View>: View {
    let spacing: CGFloat
    let content: Content

    public init(spacing: CGFloat = 18, @ViewBuilder content: () -> Content) {
        self.spacing = spacing
        self.content = content()
    }

    public var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: spacing) { content }
                .padding(.horizontal, 14)
                .padding(.vertical, 16)
                .frame(maxWidth: 720)
                .frame(maxWidth: .infinity)
        }
        .scrollDismissesKeyboard(.interactively)
        // A game screen, not a web page.
        .scrollIndicators(.hidden)
    }
}

/// Every screen: an iron header, then content scrolling over the plank wall. Replaces the
/// system navigation bar (its glass doesn't belong here) but keeps swiping back.
public struct GameScreen<Leading: View, Trailing: View, Content: View>: View {
    let title: Text
    let back: Bool
    let spacing: CGFloat
    let leading: Leading
    let trailing: Trailing
    let content: Content
    @State private var juice = Juice()

    /// - Parameter back: shows the back button (pushed screens).
    public init(
        _ title: Text, back: Bool = false, spacing: CGFloat = 18,
        @ViewBuilder leading: () -> Leading, @ViewBuilder trailing: () -> Trailing,
        @ViewBuilder content: () -> Content
    ) {
        self.title = title
        self.back = back
        self.spacing = spacing
        self.leading = leading()
        self.trailing = trailing()
        self.content = content()
    }

    public var body: some View {
        GameScroll(spacing: spacing) { content }
            .gameChrome(title, back: back, leading: { leading }, trailing: { trailing })
        .environment(juice)
        .overlay { JuiceLayer(juice: juice) }
    }
}

extension GameScreen where Leading == EmptyView {
    public init(
        _ title: Text, back: Bool = false, spacing: CGFloat = 18,
        @ViewBuilder trailing: () -> Trailing, @ViewBuilder content: () -> Content
    ) {
        self.init(title, back: back, spacing: spacing, leading: { EmptyView() }, trailing: trailing, content: content)
    }
}

extension GameScreen where Leading == EmptyView, Trailing == EmptyView {
    public init(_ title: Text, back: Bool = false, spacing: CGFloat = 18, @ViewBuilder content: () -> Content) {
        self.init(title, back: back, spacing: spacing, leading: { EmptyView() }, trailing: { EmptyView() }, content: content)
    }
}

extension View {
    /// The header, wall and swipe-back of a `GameScreen`, for screens that lay out their own
    /// content (chat).
    public func gameChrome(
        _ title: Text, back: Bool = false,
        @ViewBuilder leading: () -> some View, @ViewBuilder trailing: () -> some View
    ) -> some View {
        let header = GameHeader(title: title, back: back, leading: leading(), trailing: trailing())
        return self
            .safeAreaInset(edge: .top, spacing: 0) { header }
            .background { PlankWall() }
            .background { SwipeBack().frame(width: 0, height: 0) }
            .font(.game(.body))
            .foregroundStyle(Palette.textPrimary)
            .toolbar(.hidden, for: .navigationBar)
    }
}

/// The iron bar at the top of a screen.
struct GameHeader<Leading: View, Trailing: View>: View {
    let title: Text
    let back: Bool
    let leading: Leading
    let trailing: Trailing
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        HStack(spacing: 10) {
            if back {
                GlyphButton(text: Text("Back", bundle: .module), .left) { dismiss() }
                    .accessibilityIdentifier("back")
            }
            leading
            title
                .font(Typography.display(22, relativeTo: .title3))
                .lineLimit(1)
                .minimumScaleFactor(0.7)
                .accessibilityAddTraits(.isHeader)
                .frame(maxWidth: .infinity, alignment: .leading)
            trailing
        }
        // The bar can't grow past what leaves room for the game.
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
        .foregroundStyle(Palette.textPrimary)
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .frame(minHeight: 56)
        .background {
            VStack(spacing: 0) {
                Palette.iron
                Rectangle().fill(Palette.ironLight).frame(height: 2)
                Rectangle().fill(Palette.ironDark).frame(height: 2)
                Rectangle().fill(Palette.outline).frame(height: 2)
            }
            .ignoresSafeArea(edges: .top)
        }
    }
}

/// UIKit turns off the edge swipe when the navigation bar is hidden: turn it back on, only
/// when there is a screen to go back to.
private struct SwipeBack: UIViewControllerRepresentable {
    func makeUIViewController(context: Context) -> Controller { Controller() }
    func updateUIViewController(_ controller: Controller, context: Context) {}

    final class Controller: UIViewController, UIGestureRecognizerDelegate {
        override func viewDidAppear(_ animated: Bool) {
            super.viewDidAppear(animated)
            guard let nav = navigationController else { return }
            nav.interactivePopGestureRecognizer?.delegate = self
            nav.interactivePopGestureRecognizer?.isEnabled = true
        }

        func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
            (navigationController?.viewControllers.count ?? 0) > 1
        }
    }
}

/// One tab of the bottom bar.
public struct GameTab<ID: Hashable>: Identifiable {
    public let id: ID
    let title: Text
    let glyph: Glyph
    let badge: Int
    let identifier: String

    public init(_ id: ID, _ title: LocalizedStringKey, _ glyph: Glyph, badge: Int = 0, identifier: String) {
        self.id = id
        self.title = Text(title)
        self.glyph = glyph
        self.badge = badge
        self.identifier = identifier
    }
}

/// The iron tab bar. The current tab's tile is raised and lit; tapping it again reports the
/// same tab, so its stack can go back to the root.
public struct GameTabBar<ID: Hashable>: View {
    let tabs: [GameTab<ID>]
    let selection: ID
    let onSelect: (ID) -> Void

    public init(_ tabs: [GameTab<ID>], selection: ID, onSelect: @escaping (ID) -> Void) {
        self.tabs = tabs
        self.selection = selection
        self.onSelect = onSelect
    }

    public var body: some View {
        HStack(spacing: 4) {
            ForEach(tabs) { t in
                let on = t.id == selection
                Button { onSelect(t.id) } label: {
                    VStack(spacing: 2) {
                        GlyphIcon(t.glyph, size: 26)
                            .saturation(on ? 1 : 0.35)
                            .brightness(on ? 0 : -0.08)
                            .offset(y: on ? -1 : 0)
                            .overlay(alignment: .topTrailing) {
                                if t.badge > 0 { CountBadge(t.badge).offset(x: 10, y: -4) }
                            }
                        t.title
                            .font(Typography.display(12, relativeTo: .caption2))
                            .foregroundStyle(on ? Palette.accentLight : Palette.textSecondary)
                            .lineLimit(1)
                            .minimumScaleFactor(0.7)
                    }
                    .frame(maxWidth: .infinity, minHeight: 52)
                    .background {
                        if on { PanelFace(style: .wood, step: 2) }
                    }
                }
                .buttonStyle(.card)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(t.title)
                .accessibilityValue(t.badge > 0 ? Text(verbatim: "\(t.badge)") : Text(verbatim: ""))
                .accessibilityAddTraits(on ? [.isButton, .isSelected] : .isButton)
                .accessibilityIdentifier(t.identifier)
            }
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
        .padding(.horizontal, 8)
        .padding(.top, 10)
        .padding(.bottom, 4)
        .frame(maxWidth: 720)
        .frame(maxWidth: .infinity)
        .background {
            VStack(spacing: 0) {
                Rectangle().fill(Palette.outline).frame(height: 2)
                Rectangle().fill(Palette.ironLight).frame(height: 2)
                Palette.iron
            }
            .ignoresSafeArea(edges: .bottom)
        }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isTabBar)
    }
}

/// A small count on a red plate.
public struct CountBadge: View {
    let count: Int

    public init(_ count: Int) {
        self.count = count
    }

    public var body: some View {
        Text(verbatim: "\(count)")
            .font(.digits(.caption2))
            .foregroundStyle(Palette.textPrimary)
            .padding(.horizontal, 5)
            .padding(.vertical, 1)
            .background(NotchedRect(step: 1.5).fill(Color(rgb: 0xA83A2A)))
            .overlay(NotchedRect(step: 1.5).stroke(Palette.outline, lineWidth: 1.5))
    }
}
