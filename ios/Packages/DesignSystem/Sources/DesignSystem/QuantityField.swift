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
}

extension Character {
    fileprivate var isASCIIDigit: Bool { ("0"..."9").contains(self) }
}

/// A quantity picker: `−`, a number you can type, `+`, and an optional "Max" (DESIGN_UI §5).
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
            stepButton("minus", by: -1)
                .disabled(value <= range.lowerBound)
                .accessibilityLabel(Text("Decrease", bundle: .module))
            TextField("", text: $text, selection: $selection)
                .keyboardType(.numberPad)
                .multilineTextAlignment(.center)
                .font(.body.monospacedDigit())
                .frame(minWidth: 56, maxWidth: 90)
                .padding(.vertical, 6)
                .background(Palette.surfaceRaised, in: .rect(cornerRadius: 8))
                .focused($focused)
                .accessibilityLabel(Text(title))
                .onChange(of: text) { _, new in
                    guard let n = QuantityInput.parse(new, in: range) else { return }
                    value = n
                    // Out of range (or stray characters): show what will actually be used.
                    if new != String(n) { text = String(n) }
                }
            stepButton("plus", by: 1)
                .disabled(value >= range.upperBound)
                .accessibilityLabel(Text("Increase", bundle: .module))
            if showsMax {
                Button { set(range.upperBound) } label: { Text("Max", bundle: .module) }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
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

    private func stepButton(_ symbol: String, by delta: Int64) -> some View {
        Button { set(value + delta) } label: {
            Image(systemName: "\(symbol).circle.fill").font(.title2)
        }
        .buttonStyle(.borderless)
        .frame(minWidth: 44, minHeight: 44)
    }

    private func set(_ n: Int64) {
        value = QuantityInput.clamp(n, to: range)
        text = String(value)
    }
}
