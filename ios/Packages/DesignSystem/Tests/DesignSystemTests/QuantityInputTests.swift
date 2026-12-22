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

    private func hold(from n: Int64, up: Bool, steps: Int, in range: ClosedRange<Int64>) -> [Int64] {
        var at = n
        return (0..<steps).map { t in
            at = QuantityInput.held(at, up: up, tick: t, in: range)
            return at
        }
    }

    @Test func holdingSpeedsUpOnRoundNumbers() {
        let up = hold(from: 3, up: true, steps: 40, in: 1...50_000)
        #expect(Array(up.prefix(10)) == Array(4...13))
        #expect(up[10] == 20 && up[11] == 30, "tens, on tens")
        #expect(up[20] == 200 && up[30] == 2_000, "hundreds, then thousands")
        #expect(up[39] >= 10_000, "ten thousand within four seconds")
        let down = hold(from: 50_000, up: false, steps: 80, in: 1...50_000)
        #expect(down[9] == 49_990 && down[10] == 49_980)
        #expect(down.last == 1)
    }

    @Test func holdingStaysInRange() {
        #expect(hold(from: 1, up: true, steps: 40, in: 1...25).last == 25)
        #expect(hold(from: 1, up: true, steps: 13, in: 1...25).last == 14, "a small range never jumps")
        #expect(QuantityInput.held(.max - 1, up: true, tick: 500, in: 1...Int64.max) == .max)
        #expect(QuantityInput.held(1, up: false, tick: 500, in: 1...Int64.max) == 1)
    }
}
