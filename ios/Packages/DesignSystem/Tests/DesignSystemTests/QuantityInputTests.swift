import Testing

import DesignSystem

struct QuantityInputTests {
    @Test func typedQuantitiesAreClampedToTheRange() {
        #expect(QuantityInput.parse("12", in: 1...50) == 12)
        #expect(QuantityInput.parse("0", in: 1...50) == 1)
        #expect(QuantityInput.parse("999", in: 1...50) == 50)
        #expect(QuantityInput.parse("", in: 1...50) == nil, "an empty field keeps the last value")
        #expect(QuantityInput.parse(" 3x4 ", in: 1...50) == 34, "non-digits are ignored")
        #expect(QuantityInput.parse("-5", in: 1...50) == 5)
        #expect(QuantityInput.parse(String(repeating: "9", count: 40), in: 1...50) == 50, "no overflow")
    }

    @Test func clampingStaysInRange() {
        #expect(QuantityInput.clamp(-1, to: 1...3) == 1)
        #expect(QuantityInput.clamp(2, to: 1...3) == 2)
        #expect(QuantityInput.clamp(9, to: 1...3) == 3)
    }
}
