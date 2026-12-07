import CoreText
import SwiftUI
import UIKit

/// Colour tokens (DESIGN_UI §2). Never inline colours in features.
public enum Palette {
    public static let accent = dynamic(light: 0xC62828, dark: 0xEF5350)
    public static let surface = dynamic(light: 0xF6F4F1, dark: 0x16161A)
    public static let surfaceRaised = dynamic(light: 0xFFFFFF, dark: 0x222228)
    public static let textPrimary = dynamic(light: 0x1B1B1F, dark: 0xF2F2F5)
    public static let textSecondary = dynamic(light: 0x5F5F6A, dark: 0xA8A8B3)
    public static let success = dynamic(light: 0x2E7D32, dark: 0x66BB6A)
    public static let warning = dynamic(light: 0xE65100, dark: 0xFFA726)
    public static let danger = dynamic(light: 0xC62828, dark: 0xEF5350)
    public static let energy = dynamic(light: 0xF9A825, dark: 0xFFD54F)

    private static func dynamic(light: UInt32, dark: UInt32) -> Color {
        Color(uiColor: UIColor { traits in
            let v = traits.userInterfaceStyle == .dark ? dark : light
            return UIColor(
                red: CGFloat((v >> 16) & 0xFF) / 255, green: CGFloat((v >> 8) & 0xFF) / 255,
                blue: CGFloat(v & 0xFF) / 255, alpha: 1)
        })
    }
}

/// Typography: Audiowide for titles, the system font for body text (DESIGN_UI §1).
public enum Typography {
    public static let displayFontName = "Audiowide-Regular"

    /// Registers the bundled font once per process. Call at app launch.
    public static func registerFonts() {
        _ = registered
    }

    private static let registered: Bool = {
        guard let url = Bundle.module.url(forResource: "Audiowide-Regular", withExtension: "ttf") else {
            return false
        }
        return CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil)
    }()

    /// Scales with Dynamic Type relative to `style`.
    public static func display(_ size: CGFloat, relativeTo style: Font.TextStyle = .title) -> Font {
        .custom(displayFontName, size: size, relativeTo: style)
    }
}
