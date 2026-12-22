import SwiftUI

/// Buttons with a face that sinks onto its lip when pressed (DESIGN_UI §5).
public struct GameButtonStyle: ButtonStyle {
    public enum Kind: Sendable { case primary, secondary, danger }

    let kind: Kind
    let wide: Bool

    public init(_ kind: Kind = .secondary, wide: Bool = false) {
        self.kind = kind
        self.wide = wide
    }

    public func makeBody(configuration: Configuration) -> some View {
        Face(kind: kind, wide: wide, configuration: configuration)
    }

    private struct Face: View {
        let kind: Kind
        let wide: Bool
        let configuration: Configuration
        @Environment(\.isEnabled) private var enabled
        @Environment(\.quietTaps) private var quiet

        var body: some View {
            let c = colors
            let sunk = configuration.isPressed ? 3.0 : 0
            configuration.label
                .font(Typography.display(16, relativeTo: .headline))
                .foregroundStyle(c.text)
                .multilineTextAlignment(.center)
                .padding(.horizontal, 14)
                .padding(.vertical, 8)
                .frame(maxWidth: wide ? .infinity : nil, minHeight: 41)
                .background {
                    ZStack {
                        NotchedRect().fill(Palette.outline)
                        NotchedRect().fill(c.light).padding(.init(top: 2, leading: 2, bottom: 2, trailing: 2))
                        NotchedRect().fill(c.face).padding(.init(top: 4, leading: 2, bottom: 2, trailing: 2))
                    }
                }
                .offset(y: sunk)
                .padding(.bottom, 4)
                .background(alignment: .bottom) {
                    // The lip the face sinks onto.
                    ZStack {
                        NotchedRect().fill(Palette.outline)
                        NotchedRect().fill(c.lip).padding(2)
                    }
                    .padding(.top, 8)
                }
                .contentShape(Rectangle())
                .saturation(enabled ? 1 : 0.25)
                .opacity(enabled ? 1 : 0.65)
                .animation(.linear(duration: 0.05), value: configuration.isPressed)
                .onChange(of: configuration.isPressed) { _, down in
                    if down { Feedback.shared.play(.tap, audible: !quiet) }
                }
        }

        private var colors: (face: Color, light: Color, lip: Color, text: Color) {
            switch kind {
            case .primary: (Palette.accent, Palette.accentLight, Palette.accentDark, Palette.textOnBright)
            case .secondary: (Color(rgb: 0x5A4130), Color(rgb: 0x82614A), Color(rgb: 0x33231A), Palette.textPrimary)
            case .danger: (Color(rgb: 0x8A3227), Color(rgb: 0xB35545), Color(rgb: 0x4A1913), Palette.textPrimary)
            }
        }
    }
}

extension ButtonStyle where Self == GameButtonStyle {
    public static func game(_ kind: GameButtonStyle.Kind = .secondary, wide: Bool = false) -> GameButtonStyle {
        GameButtonStyle(kind, wide: wide)
    }
}

/// Whole cards and rows that open something: the card dips slightly.
public struct CardButtonStyle: ButtonStyle {
    public init() {}

    public func makeBody(configuration: Configuration) -> some View {
        Card(configuration: configuration)
    }

    private struct Card: View {
        let configuration: Configuration
        @Environment(\.quietTaps) private var quiet

        var body: some View {
            configuration.label
                .contentShape(Rectangle())
                .offset(y: configuration.isPressed ? 2 : 0)
                .brightness(configuration.isPressed ? -0.06 : 0)
                .animation(.linear(duration: 0.05), value: configuration.isPressed)
                .onChange(of: configuration.isPressed) { _, down in
                    if down { Feedback.shared.play(.tap, audible: !quiet) }
                }
        }
    }
}

extension ButtonStyle where Self == CardButtonStyle {
    public static var card: CardButtonStyle { CardButtonStyle() }
}

/// A square iron button holding one glyph.
public struct GlyphButton: View {
    let label: Text
    let glyph: Glyph
    let action: () -> Void
    @Environment(\.isEnabled) private var enabled

    public init(_ label: LocalizedStringKey, _ glyph: Glyph, action: @escaping () -> Void) {
        self.init(text: Text(label), glyph, action: action)
    }

    public init(text: Text, _ glyph: Glyph, action: @escaping () -> Void) {
        label = text
        self.glyph = glyph
        self.action = action
    }

    public var body: some View {
        Button(action: action) {
            GlyphIcon(glyph, size: 22)
                .padding(9)
                .plate(.iron)
                .frame(minWidth: 44, minHeight: 44)
        }
        .buttonStyle(.card)
        .saturation(enabled ? 1 : 0)
        .opacity(enabled ? 1 : 0.5)
        .accessibilityLabel(label)
    }
}

/// The main call to action of a screen.
public struct PrimaryButton: View {
    let title: LocalizedStringKey
    let glyph: Glyph?
    let isLoading: Bool
    let action: () -> Void

    public init(_ title: LocalizedStringKey, glyph: Glyph? = nil, isLoading: Bool = false, action: @escaping () -> Void) {
        self.title = title
        self.glyph = glyph
        self.isLoading = isLoading
        self.action = action
    }

    public var body: some View {
        Button(action: action) {
            ZStack {
                HStack(spacing: 8) {
                    if let glyph { GlyphIcon(glyph) }
                    Text(title)
                }
                .opacity(isLoading ? 0 : 1)
                if isLoading { WorkingDots() }
            }
        }
        .buttonStyle(.game(.primary, wide: true))
        .disabled(isLoading)
        .accessibilityLabel(Text(title))
    }
}

/// Three blocks lighting up in turn, instead of the system spinner.
public struct WorkingDots: View {
    let color: Color
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(color: Color = Palette.textOnBright) {
        self.color = color
    }

    public var body: some View {
        TimelineView(.periodic(from: .now, by: 0.25)) { ctx in
            let lit = Int(ctx.date.timeIntervalSinceReferenceDate * 4) % 4
            HStack(spacing: 5) {
                ForEach(0..<3, id: \.self) { i in
                    Rectangle().fill(color).frame(width: 7, height: 7)
                        .opacity(reduceMotion || i < lit ? 1 : 0.3)
                }
            }
        }
        .accessibilityElement()
        .accessibilityLabel(Text("Loading", bundle: .module))
    }
}

/// An iron lever: down and dark when off, thrown over a glowing slot when on. VoiceOver and UI
/// tests still see a switch.
public struct LeverToggleStyle: ToggleStyle {
    public init() {}

    public func makeBody(configuration: Configuration) -> some View {
        Button {
            configuration.isOn.toggle()
            Feedback.shared.play(.lever)
        } label: {
            Lever(isOn: configuration.isOn)
        }
        .buttonStyle(.plain)
        .accessibilityRepresentation {
            Toggle(isOn: configuration.$isOn) { configuration.label }.toggleStyle(.switch)
        }
    }

    private struct Lever: View {
        let isOn: Bool
        @Environment(\.isEnabled) private var enabled
        @Environment(\.accessibilityReduceMotion) private var reduceMotion

        var body: some View {
            ZStack(alignment: .bottom) {
                // The stick turns around a point behind the middle of the slot, so its foot
                // never shows.
                VStack(spacing: 0) {
                    ZStack(alignment: .top) {
                        Rectangle().fill(isOn ? Palette.energy : Palette.ironLight)
                        Rectangle().fill(.white.opacity(0.3)).frame(height: 3)
                    }
                    .frame(width: 14, height: 12)
                    .padding(2)
                    .background(Palette.outline)
                    HStack(spacing: 0) {
                        Rectangle().fill(Color(rgb: 0xA9ABB3))
                        Rectangle().fill(Color(rgb: 0x73757D))
                    }
                    .frame(width: 6, height: 20)
                    .padding(.horizontal, 2)
                    .background(Palette.outline)
                }
                .rotationEffect(.degrees(isOn ? 32 : -32), anchor: .bottom)
                .animation(reduceMotion ? nil : .spring(duration: 0.22, bounce: 0.4), value: isOn)
                .padding(.bottom, 9)
                // The slot, in front of the stick.
                HStack(spacing: 0) {
                    Rectangle().fill(isOn ? Palette.success : Palette.successDark.opacity(0.4))
                    Rectangle().fill(isOn ? Palette.accentDark.opacity(0.3) : Color(rgb: 0x5C2A20))
                }
                .frame(width: 40, height: 10)
                .padding(4)
                .plate(.well)
            }
            .padding(.bottom, 4)
            .frame(width: 60, height: 48)
            .contentShape(Rectangle())
            .opacity(enabled ? 1 : 0.5)
        }
    }
}

extension ToggleStyle where Self == LeverToggleStyle {
    public static var lever: LeverToggleStyle { LeverToggleStyle() }
}

/// Tabs cut from one plank, replacing the segmented control.
public struct NotchedPicker<Value: Hashable>: View {
    public struct Option: Identifiable {
        public let id: Value
        let title: Text

        public init(_ id: Value, _ title: LocalizedStringKey) {
            self.id = id
            self.title = Text(title)
        }

        public init(_ id: Value, text: Text) {
            self.id = id
            title = text
        }
    }

    @Binding var selection: Value
    let options: [Option]
    @Environment(\.dynamicTypeSize) private var size

    public init(selection: Binding<Value>, _ options: [Option]) {
        _selection = selection
        self.options = options
    }

    public var body: some View {
        // At accessibility sizes the labels need the full width each.
        let layout = size.isAccessibilitySize
            ? AnyLayout(VStackLayout(spacing: 4)) : AnyLayout(HStackLayout(spacing: 4))
        layout {
            ForEach(options) { o in
                let on = o.id == selection
                Button { selection = o.id } label: {
                    o.title
                        .font(Typography.display(15, relativeTo: .subheadline))
                        .lineLimit(1)
                        .minimumScaleFactor(0.75)
                        .foregroundStyle(on ? Palette.textOnBright : Palette.textSecondary)
                        .padding(.horizontal, 6)
                        .frame(maxWidth: .infinity, minHeight: 40)
                        .background {
                            if on {
                                ZStack {
                                    NotchedRect(step: 2).fill(Palette.accentLight)
                                    NotchedRect(step: 2).fill(Palette.accent).padding(.top, 2)
                                }
                            }
                        }
                        .frame(minHeight: 44)
                }
                .buttonStyle(.card)
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
        .padding(.horizontal, 5)
        .plate(.well, step: 3)
        .accessibilityElement(children: .contain)
    }
}

/// A search field with its glyph and a clear button.
public struct SearchField: View {
    let prompt: LocalizedStringKey
    @Binding var text: String

    public init(_ prompt: LocalizedStringKey, text: Binding<String>) {
        self.prompt = prompt
        _text = text
    }

    public var body: some View {
        HStack(spacing: 8) {
            GlyphIcon(.search, size: 18)
            TextField(prompt, text: $text, prompt: Text(prompt).foregroundStyle(Palette.placeholder))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.search)
            if !text.isEmpty {
                Button { text = "" } label: {
                    GlyphIcon(.close, size: 14).frame(minWidth: 44, minHeight: 44)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text("Clear search", bundle: .module))
            }
        }
        .fieldStyle()
    }
}
