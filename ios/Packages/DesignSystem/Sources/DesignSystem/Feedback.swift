import AVFoundation
import Observation
import os
import SwiftUI
import UIKit

/// Short sounds and taps for things that really happened (DESIGN_UI §7). Sounds play in the
/// ambient session: the silent switch mutes them and the player's own music keeps going.
@MainActor
@Observable
public final class Feedback {
    public static let shared = Feedback()

    /// File names in `Resources/Sounds` (made by `tools/gen-sounds`).
    public enum Cue: String, CaseIterable, Sendable {
        case tap, lever, produce, coin, hammer, claim, quest
        case levelUp = "level_up"
        case upgrade, hit, crit, hurt, victory, defeat, refuse

        /// Frequent cues sit under everything else.
        var volume: Float {
            switch self {
            case .tap: 0.3
            case .produce: 0.25
            case .lever, .hit, .hurt: 0.5
            default: 0.7
            }
        }
    }

    private enum Key {
        static let sound = "feedback.sound"
        static let haptics = "feedback.haptics"
    }

    public var soundOn: Bool {
        didSet { defaults.set(soundOn, forKey: Key.sound) }
    }
    public var hapticsOn: Bool {
        didSet { defaults.set(hapticsOn, forKey: Key.haptics) }
    }

    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private let sounds = SoundPlayer()
    @ObservationIgnored private lazy var light = UIImpactFeedbackGenerator(style: .light)
    @ObservationIgnored private lazy var rigid = UIImpactFeedbackGenerator(style: .rigid)
    @ObservationIgnored private lazy var heavy = UIImpactFeedbackGenerator(style: .heavy)
    @ObservationIgnored private lazy var notice = UINotificationFeedbackGenerator()

    /// Both are on until the player turns them off.
    package init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        soundOn = defaults.object(forKey: Key.sound) as? Bool ?? true
        hapticsOn = defaults.object(forKey: Key.haptics) as? Bool ?? true
    }

    /// - Parameter audible: `false` keeps only the haptic (clicks where taps are quiet).
    public func play(_ cue: Cue, audible: Bool = true) {
        if soundOn && audible { Task { [sounds] in await sounds.play(cue) } }
        if hapticsOn { tap(cue) }
    }

    nonisolated package static func hasSound(_ cue: Cue) -> Bool {
        Bundle.module.url(forResource: cue.rawValue, withExtension: "wav") != nil
    }

    private func tap(_ cue: Cue) {
        switch cue {
        case .tap, .coin: light.impactOccurred(intensity: 0.6)
        case .lever, .hit: rigid.impactOccurred(intensity: 0.7)
        case .hammer, .crit, .hurt: heavy.impactOccurred()
        case .claim, .quest, .levelUp, .upgrade, .victory: notice.notificationOccurred(.success)
        case .defeat, .refuse: notice.notificationOccurred(.warning)
        // Production ticks every few seconds: heard, never felt.
        case .produce: break
        }
    }
}

extension EnvironmentValues {
    /// Buttons below don't click (Home, DESIGN_UI §7). Haptics stay.
    @Entry public var quietTaps: Bool = false
}

/// Owns the audio players off the main actor, so a cold start never delays a frame.
private actor SoundPlayer {
    private var players: [Feedback.Cue: AVAudioPlayer] = [:]
    private var sessionReady = false
    private let log = Logger(subsystem: Bundle.main.bundleIdentifier ?? "idlecrafter", category: "sound")

    func play(_ cue: Feedback.Cue) {
        if !sessionReady {
            sessionReady = true
            do {
                try AVAudioSession.sharedInstance().setCategory(.ambient, options: .mixWithOthers)
            } catch {
                log.error("audio session unavailable")
            }
        }
        guard let player = player(for: cue) else { return }
        player.currentTime = 0
        player.play()
    }

    private func player(for cue: Feedback.Cue) -> AVAudioPlayer? {
        if let hit = players[cue] { return hit }
        guard let url = Bundle.module.url(forResource: cue.rawValue, withExtension: "wav"),
              let made = try? AVAudioPlayer(contentsOf: url)
        else {
            log.error("sound missing: \(cue.rawValue, privacy: .public)")
            return nil
        }
        made.volume = cue.volume
        made.prepareToPlay()
        players[cue] = made
        return made
    }
}
