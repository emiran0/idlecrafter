import CoreText
import SwiftUI

/// Colour tokens of the Workshop look (DESIGN_UI §2): dark wood, iron and forge light. One
/// fixed look, so every token is a single colour. Never inline colours in features.
public enum Palette {
    /// Behind everything: the workshop wall.
    public static let surface = Color(rgb: Hex.surface)
    /// Panel faces.
    public static let surfaceRaised = Color(rgb: Hex.surfaceRaised)
    /// Sunken areas: fields, slots, bar tracks.
    public static let well = Color(rgb: Hex.well)
    /// Panel bevels and outlines.
    public static let woodLight = Color(rgb: 0x6B4C33)
    public static let woodDark = Color(rgb: 0x24170F)
    public static let outline = Color(rgb: 0x120B07)
    /// Headers, the tab bar, section plates.
    public static let iron = Color(rgb: Hex.iron)
    public static let ironLight = Color(rgb: 0x63656D)
    public static let ironDark = Color(rgb: 0x1E1F23)

    public static let textPrimary = Color(rgb: Hex.textPrimary)
    public static let textSecondary = Color(rgb: Hex.textSecondary)
    /// Hints inside empty fields; readable on `well`.
    public static let placeholder = Color(rgb: Hex.placeholder)
    /// Text on ember, brass and moss button faces.
    public static let textOnBright = Color(rgb: Hex.textOnBright)

    /// Ember: the main action and whatever is selected.
    public static let accent = Color(rgb: Hex.accent)
    public static let accentLight = Color(rgb: 0xF2AE6B)
    public static let accentDark = Color(rgb: 0x7E3F16)
    public static let success = Color(rgb: Hex.success)
    public static let successDark = Color(rgb: 0x46572A)
    public static let warning = Color(rgb: Hex.warning)
    public static let danger = Color(rgb: Hex.danger)
    /// Brass: gold and energy.
    public static let energy = Color(rgb: Hex.energy)

    /// Raw values, for the contrast tests.
    package enum Hex {
        package static let surface: UInt32 = 0x1F150F
        package static let surfaceRaised: UInt32 = 0x3A291D
        package static let well: UInt32 = 0x22170F
        package static let iron: UInt32 = 0x35363C
        package static let textPrimary: UInt32 = 0xF3E6CB
        package static let textSecondary: UInt32 = 0xC9B292
        package static let placeholder: UInt32 = 0xA08B6E
        package static let textOnBright: UInt32 = 0x23140A
        package static let accent: UInt32 = 0xE08B43
        package static let success: UInt32 = 0xA3BD62
        package static let warning: UInt32 = 0xE9AE52
        package static let danger: UInt32 = 0xEE8A72
        package static let energy: UInt32 = 0xE8BC55
    }

    /// WCAG contrast ratio of two `0xRRGGBB` colours.
    package static func contrast(_ a: UInt32, _ b: UInt32) -> Double {
        func luminance(_ v: UInt32) -> Double {
            func channel(_ shift: UInt32) -> Double {
                let c = Double((v >> shift) & 0xFF) / 255
                return c <= 0.03928 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4)
            }
            return 0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
        }
        let (x, y) = (luminance(a), luminance(b))
        return (max(x, y) + 0.05) / (min(x, y) + 0.05)
    }
}

extension Color {
    init(rgb v: UInt32) {
        self.init(
            .sRGB, red: Double((v >> 16) & 0xFF) / 255, green: Double((v >> 8) & 0xFF) / 255,
            blue: Double(v & 0xFF) / 255, opacity: 1)
    }
}

/// Typography: Pixelify Sans for titles and numbers on plates, Alegreya Sans for reading
/// (DESIGN_UI §1). Both are bundled under the SIL Open Font License.
public enum Typography {
    package static let files = ["PixelifySans", "AlegreyaSans-Regular", "AlegreyaSans-Medium", "AlegreyaSans-Bold"]
    public static let displayFontName = "PixelifySans-Regular"

    /// Registers the bundled fonts once per process. Call at app launch.
    public static func registerFonts() {
        _ = registered
    }

    private static let registered: Bool = files.allSatisfy { file in
        guard let url = Bundle.module.url(forResource: file, withExtension: "ttf") else { return false }
        return CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil)
    }

    /// Scales with Dynamic Type relative to `style`.
    public static func display(_ size: CGFloat, relativeTo style: Font.TextStyle = .title) -> Font {
        .custom(displayFontName, size: size, relativeTo: style).weight(.semibold)
    }
}

extension Font {
    /// Body text in Alegreya Sans, sized to sit where the system style would.
    public static func game(_ style: Font.TextStyle, _ weight: Font.Weight = .regular) -> Font {
        let name = switch weight {
        case .regular, .light, .thin, .ultraLight: "AlegreyaSans-Medium"
        default: "AlegreyaSans-Bold"
        }
        return .custom(name, size: size(style), relativeTo: style)
    }

    /// Numbers and short labels in the pixel face.
    public static func digits(_ style: Font.TextStyle) -> Font {
        .custom(Typography.displayFontName, size: size(style) * 0.95, relativeTo: style).weight(.medium).monospacedDigit()
    }

    /// The x-height is small, so sizes run a little above the system's.
    private static func size(_ style: Font.TextStyle) -> CGFloat {
        switch style {
        case .largeTitle: 34
        case .title: 29
        case .title2: 24
        case .title3: 21.5
        case .headline, .body: 18.5
        case .callout: 17.5
        case .subheadline: 16.5
        case .footnote: 15
        case .caption: 14.5
        case .caption2: 13.5
        default: 18.5
        }
    }
}
