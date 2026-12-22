import SwiftUI

/// Parsing and clamping for `QuantityField`, kept apart so it can be tested without a view.
package enum QuantityInput {
    /// The quantity typed so far: digits only (anything else is ignored), clamped to `range`.
    /// `nil` while the field is empty, so the player can clear it and type a new number.
    package static func parse(_ text: String, in range: ClosedRange<Int64>) -> Int64? {
        let digits = text.filter(\.isASCIIDigit).prefix(18)
        guard let n = Int64(digits) else { return nil }
        return clamp(n, to: range)
    }

    package static func clamp(_ n: Int64, to range: ClosedRange<Int64>) -> Int64 {
        min(max(n, range.lowerBound), range.upperBound)
    }

    /// Steps of a held button before the next power of ten.
    package static let stepsPerSize = 10

    /// The value after step number `tick` (from 0) of a held + or −. Steps grow 1, 10, 100…
    /// and land on round numbers, but never pass a tenth of the range.
    package static func held(_ n: Int64, up: Bool, tick: Int, in range: ClosedRange<Int64>) -> Int64 {
        let (span, overflow) = range.upperBound.subtractingReportingOverflow(range.lowerBound)
        let most = overflow ? Int64.max / 10 : span / 10
        var size: Int64 = 1
        for _ in 0..<(max(tick, 0) / stepsPerSize) where size <= most / 10 { size *= 10 }
        let at = clamp(n, to: range)
        // The next multiple of `size` in that direction.
        let below = at - (at % size + size) % size
        let (next, over) = up
            ? below.addingReportingOverflow(size)
            : (below == at ? at.subtractingReportingOverflow(size) : (below, false))
        return over ? (up ? range.upperBound : range.lowerBound) : clamp(next, to: range)
    }
}

extension Character {
    fileprivate var isASCIIDigit: Bool { ("0"..."9").contains(self) }
}

/// + or −: a tap is one step; holding keeps stepping, faster and faster.
private struct StepButton: View {
    let glyph: Glyph
    let tap: () -> Void
    let held: (Int) -> Void
    @State private var pressed = false
    /// Steps since the button was pressed; 0 is a plain tap.
    @State private var steps = 0
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        Button {
            // Letting go after a hold isn't one more tap.
            if steps == 0 { tap() }
        } label: {
            GlyphIcon(glyph, size: 16)
                .padding(10)
                .plate(.iron)
                .frame(minWidth: 44, minHeight: 44)
        }
        .buttonStyle(PressReporting(pressed: $pressed))
        // Applied here, not in the loop, so each step sees the current value and range.
        .onChange(of: steps) { _, n in if n > 0 { held(n - 1) } }
        .task(id: pressed && enabled) {
            guard pressed && enabled else {
                // After the button's own action has run.
                try? await Task.sleep(for: .milliseconds(50))
                if !Task.isCancelled { steps = 0 }
                return
            }
            steps = 0
            try? await Task.sleep(for: .milliseconds(400))
            while !Task.isCancelled {
                steps += 1
                try? await Task.sleep(for: .milliseconds(100))
            }
        }
    }
}

/// `.card`, telling its button when it is held.
private struct PressReporting: ButtonStyle {
    @Binding var pressed: Bool

    func makeBody(configuration: Configuration) -> some View {
        CardButtonStyle().makeBody(configuration: configuration)
            .onChange(of: configuration.isPressed) { _, down in pressed = down }
    }
}

/// A quantity picker: `−`, a number you can type, `+` (hold either to go faster), and an optional "Max" (DESIGN_UI §5).
/// The value always stays in `range`; while the field is being edited an empty or invalid
/// entry keeps the last good value.
public struct QuantityField: View {
    let title: LocalizedStringKey
    @Binding var value: Int64
    let range: ClosedRange<Int64>
    let showsMax: Bool
    @State private var text = ""
    @State private var selection: TextSelection?
    @FocusState private var focused: Bool

    public init(_ title: LocalizedStringKey, value: Binding<Int64>, in range: ClosedRange<Int64>, showsMax: Bool = true) {
        self.title = title
        _value = value
        self.range = range
        self.showsMax = showsMax
    }

    public var body: some View {
        HStack(spacing: 8) {
            Text(title)
            Spacer(minLength: 4)
            stepButton(.minus, by: -1)
                .disabled(value <= range.lowerBound)
                .accessibilityLabel(Text("Decrease", bundle: .module))
            TextField("", text: $text, selection: $selection)
                .keyboardType(.numberPad)
                .multilineTextAlignment(.center)
                .font(.digits(.body))
                .foregroundStyle(Palette.textPrimary)
                .frame(minWidth: 52, maxWidth: 90, minHeight: 40)
                .plate(.well)
                .focused($focused)
                .accessibilityLabel(Text(title))
                .onChange(of: text) { _, new in
                    guard let n = QuantityInput.parse(new, in: range) else { return }
                    value = n
                    // Out of range (or stray characters): show what will actually be used.
                    if new != String(n) { text = String(n) }
                }
            stepButton(.plus, by: 1)
                .disabled(value >= range.upperBound)
                .accessibilityLabel(Text("Increase", bundle: .module))
            if showsMax {
                Button { set(range.upperBound) } label: { Text("Max", bundle: .module) }
                    .buttonStyle(.game())
                    .disabled(value >= range.upperBound)
            }
        }
        .onAppear { set(value) }
        .onChange(of: value) { _, new in
            if QuantityInput.parse(text, in: range) != new { text = String(new) }
        }
        .onChange(of: range) { _, _ in set(value) }
        .onChange(of: focused) { _, isFocused in
            if isFocused {
                // Typing replaces the number instead of adding to it (wherever the tap put the
                // cursor: "1" + "10" must not become "101").
                selection = TextSelection(range: text.startIndex..<text.endIndex)
            } else {
                // Leaving the field shows what will actually be used.
                text = String(value)
            }
        }
        .toolbar {
            // The number pad has no return key: without this the keyboard can't be put away
            // and covers the button below (Sell, Buy, Queue). Only the field being edited adds it.
            if focused {
                ToolbarItemGroup(placement: .keyboard) {
                    Spacer()
                    Button { focused = false } label: { Text("Done", bundle: .module) }
                        .accessibilityIdentifier("quantity.done")
                }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityAdjustableAction { direction in
            switch direction {
            case .increment: set(value + 1)
            case .decrement: set(value - 1)
            @unknown default: break
            }
        }
    }

    private func stepButton(_ glyph: Glyph, by delta: Int64) -> some View {
        StepButton(glyph: glyph) {
            set(value + delta)
        } held: { tick in
            set(QuantityInput.held(value, up: delta > 0, tick: tick, in: range))
        }
    }

    private func set(_ n: Int64) {
        value = QuantityInput.clamp(n, to: range)
        text = String(value)
    }
}
