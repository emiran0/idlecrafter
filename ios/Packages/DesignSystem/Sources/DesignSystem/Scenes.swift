import SwiftUI

/// What drifts through a scene. The names come from content (`ambience`, CONTENT §3); an
/// unknown one draws nothing.
public enum Ambience: String, Sendable, CaseIterable {
    case embers, leaves, bubbles, dust, steam
}

/// Whether decorative loops may run: in the foreground, on screen, not in Low Power Mode and
/// not with Reduce Motion (DESIGN_UI §7).
private struct LoopsWhenIdle: ViewModifier {
    @Binding var running: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var phase
    @State private var visible = false
    @State private var lowPower = ProcessInfo.processInfo.isLowPowerModeEnabled

    func body(content: Content) -> some View {
        content
            .onAppear { visible = true }
            .onDisappear { visible = false }
            .task {
                for await _ in NotificationCenter.default.notifications(named: .NSProcessInfoPowerStateDidChange).map({ _ in () }) {
                    lowPower = ProcessInfo.processInfo.isLowPowerModeEnabled
                }
            }
            .onChange(of: visible && phase == .active && !lowPower && !reduceMotion, initial: true) { _, on in
                running = on
            }
    }
}

extension View {
    /// Keeps `running` true only while a decorative loop is allowed to run.
    public func decorativeLoop(_ running: Binding<Bool>) -> some View {
        modifier(LoopsWhenIdle(running: running))
    }
}

/// A 96×48 pixel scene with its drifting particles, cropped to fill. Decorative: whatever it
/// belongs to carries the name.
public struct SceneView: View {
    let key: String?
    let ambience: Ambience?
    @Environment(\.iconProvider) private var provider
    @State private var loaded: (key: String, image: UIImage)?
    @State private var running = false

    /// `key` nil (or not downloaded yet): the bundled workshop.
    public init(key: String?, ambience: Ambience?) {
        self.key = key
        self.ambience = ambience
    }

    public var body: some View {
        // Fill whatever space the parent gives, keeping the ground line in view.
        Color.clear
            .overlay(alignment: .bottom) {
                if let image = image {
                    Image(uiImage: image).resizable().interpolation(.none).scaledToFill()
                }
            }
            .overlay {
                if let ambience, running { AmbienceLayer(kind: ambience) }
            }
            .clipped()
            .decorativeLoop($running)
            .accessibilityHidden(true)
            .task(id: key) {
                guard let key, provider.cachedIcon(for: key) == nil else { return }
                if let image = await provider.icon(for: key) { loaded = (key, image) }
            }
    }

    private var image: UIImage? {
        if let key {
            if let loaded, loaded.key == key { return loaded.image }
            if let hit = provider.cachedIcon(for: key) { return hit }
        }
        return BundledArt.image("workshop")
    }
}

/// Particles as a pure function of time, stepped at 12 fps like the art.
struct AmbienceLayer: View {
    let kind: Ambience

    var body: some View {
        TimelineView(.animation(minimumInterval: 1.0 / 12)) { ctx in
            Canvas { g, size in
                let t = ctx.date.timeIntervalSinceReferenceDate
                for i in 0..<count { draw(i, at: t, in: size, &g) }
            }
        }
        .allowsHitTesting(false)
    }

    private var count: Int {
        switch kind {
        case .embers: 16
        case .leaves: 9
        case .bubbles: 10
        case .dust: 14
        case .steam: 8
        }
    }

    private func draw(_ i: Int, at t: Double, in size: CGSize, _ g: inout GraphicsContext) {
        // One pixel of the art, on screen.
        let px = max(size.width / 96, 1.5)
        let life = 3.5 + 4 * Noise.unit(i, 1)
        let turn = t / life + Noise.unit(i, 2)
        let p = turn - turn.rounded(.down)
        // A new column every time round.
        let round = Int(turn.rounded(.down)) % 1000
        let x0 = Noise.unit(i, 100 + round)
        let sway = sin(p * .pi * 4 + Double(i))
        var x = x0 * size.width
        var y = 0.0
        var w = px
        var h = px
        let color: Color
        var alpha = min(p * 5, (1 - p) * 3, 1)
        switch kind {
        case .embers:
            x += sway * 4 * px
            y = size.height * (0.95 - 0.8 * p)
            color = i % 3 == 0 ? Palette.energy : Palette.accent
        case .leaves:
            x += (p * 26 + sway * 4) * px
            y = size.height * (0.05 + 0.9 * p)
            w = 2 * px
            color = [Color(rgb: 0xC9722F), Color(rgb: 0xA3BD62), Color(rgb: 0xD9A441)][i % 3]
        case .bubbles:
            x += sway * px
            y = size.height * (0.95 - 0.35 * p)
            if i.isMultiple(of: 3) { w = 2 * px; h = 2 * px }
            color = Color(rgb: 0xC7E3DF)
        case .dust:
            x += (p * 8 + sway * 2) * px
            y = size.height * (0.2 + 0.6 * Noise.unit(i, 200 + round) + 0.08 * p)
            color = Color(rgb: 0xE8D3A6)
            alpha *= 0.45
        case .steam:
            x = size.width * (0.45 + 0.4 * x0) + sway * 3 * px
            y = size.height * (0.6 - 0.5 * p)
            let grow = (1 + 3 * p).rounded()
            w = grow * px
            h = grow * px
            color = .white
            alpha *= 0.28
        }
        // Snap to the art's pixel grid.
        let r = CGRect(x: (x / px).rounded() * px, y: (y / px).rounded() * px, width: w, height: h)
        g.fill(Path(r), with: .color(color.opacity(max(alpha, 0))))
    }
}

/// A scene framed like a window, with something standing in front of it.
public struct SceneHeader<Content: View>: View {
    let scene: String?
    let ambience: Ambience?
    /// On a phone; wide windows get more, so the scene isn't cropped to a strip.
    let height: CGFloat
    let content: Content
    @State private var width: CGFloat = 0

    public init(scene: String?, ambience: Ambience?, height: CGFloat = 150, @ViewBuilder content: () -> Content) {
        self.scene = scene
        self.ambience = ambience
        self.height = height
        self.content = content()
    }

    public var body: some View {
        VStack(spacing: 0) {
            SceneView(key: scene, ambience: ambience)
                .frame(height: max(height, width * 0.38))
                .padding(4)
                .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
            content
                .padding(12)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .background(PanelFace(style: .wood))
    }
}
