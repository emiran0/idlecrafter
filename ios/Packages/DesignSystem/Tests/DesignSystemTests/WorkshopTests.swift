import DesignSystem
import Foundation
import SwiftUI
import Testing
import UIKit

struct WorkshopTests {
    /// DESIGN_UI §8: text needs 4.5:1 on every surface it is used on.
    @Test(arguments: [
        Palette.Hex.textPrimary, Palette.Hex.textSecondary, Palette.Hex.accent, Palette.Hex.success,
        Palette.Hex.warning, Palette.Hex.danger, Palette.Hex.energy,
    ])
    func textIsReadableOnEverySurface(_ text: UInt32) {
        for face in [Palette.Hex.surface, Palette.Hex.surfaceRaised, Palette.Hex.well, Palette.Hex.iron] {
            #expect(Palette.contrast(text, face) >= 4.5, "\(String(text, radix: 16)) on \(String(face, radix: 16))")
        }
    }

    @Test func textOnBrightFacesIsReadable() {
        #expect(Palette.contrast(Palette.Hex.placeholder, Palette.Hex.well) >= 4.5)
        #expect(Palette.contrast(Palette.Hex.textOnBright, Palette.Hex.accent) >= 4.5)
    }

    @MainActor
    @Test func bundledArtSoundsAndFontsExist() {
        for g in Glyph.allCases { #expect(g.image != nil, "\(g.rawValue)") }
        for s in ["hero", "workshop"] { #expect(BundledArt.image(s) != nil, "\(s)") }
        for c in Feedback.Cue.allCases { #expect(Feedback.hasSound(c), "\(c.rawValue)") }
        Typography.registerFonts()
        for f in [Typography.displayFontName, "AlegreyaSans-Medium", "AlegreyaSans-Bold"] {
            #expect(UIFont(name: f, size: 12) != nil, "\(f)")
        }
    }

    @MainActor
    @Test func feedbackIsOnUntilTurnedOff() throws {
        let name = "feedback-tests"
        let defaults = try #require(UserDefaults(suiteName: name))
        defaults.removePersistentDomain(forName: name)
        let first = Feedback(defaults: defaults)
        #expect(first.soundOn && first.hapticsOn)
        first.soundOn = false
        let second = Feedback(defaults: defaults)
        #expect(!second.soundOn && second.hapticsOn, "the choice is kept")
    }
}

struct CountdownTests {
    /// D60: a timer opens on its full length and ends on 0:00.
    @Test func roundsToTheNearestSecond() {
        #expect(Format.countdown(5) == "0:05")
        #expect(Format.countdown(4.4) == "0:04")
        #expect(Format.countdown(0.6) == "0:01")
        #expect(Format.countdown(0.4) == "0:00")
        #expect(Format.countdown(-3) == "0:00")
    }
}

struct TurnoverScheduleTests {
    private let start = Date(timeIntervalSinceReferenceDate: 1_000)

    private func offsets(_ s: TurnoverSchedule, _ n: Int = 4) -> [Double] {
        s.entries(from: start, mode: .normal).prefix(n).map { ($0.timeIntervalSince(start) * 100).rounded() / 100 }
    }

    @Test func redrawsOncePerTurnover() {
        #expect(offsets(TurnoverSchedule(next: start.addingTimeInterval(3), every: 5)) == [0, 3.02, 8.02, 13.02])
        // Opened long after the last known turnover: same rhythm.
        #expect(offsets(TurnoverSchedule(next: start.addingTimeInterval(-12), every: 5)) == [0, 3.02, 8.02, 13.02])
    }

    @Test func endsWithItsTimer() {
        #expect(offsets(TurnoverSchedule(next: start.addingTimeInterval(3))) == [0, 3.02])
        #expect(offsets(TurnoverSchedule(next: start.addingTimeInterval(-3))) == [0])
        #expect(offsets(TurnoverSchedule(next: start.addingTimeInterval(3), every: 0)) == [0, 3.02])
        #expect(offsets(TurnoverSchedule(next: start.addingTimeInterval(4), every: 4, until: start.addingTimeInterval(8))) == [0, 4.02, 8.02])
    }
}
