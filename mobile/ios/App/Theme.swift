import SwiftUI
import UIKit

/// Native SwiftUI mirror of `design-system/tokens.css` (Paper light default, Lamplight dark, green primary).
enum GroceriesThemeMode: String, CaseIterable {
    case system
    case dark
    case light

    var colorScheme: ColorScheme? {
        switch self {
        case .system: nil
        case .dark: .dark
        case .light: .light
        }
    }
}

private func groceriesColor(light: UInt32, dark: UInt32) -> Color {
    Color(uiColor: UIColor { traits in
        let hex = traits.userInterfaceStyle == .dark ? dark : light
        return UIColor(
            red: CGFloat((hex >> 16) & 0xFF) / 255,
            green: CGFloat((hex >> 8) & 0xFF) / 255,
            blue: CGFloat(hex & 0xFF) / 255,
            alpha: 1
        )
    })
}

extension Color {
    static let groceriesBg = groceriesColor(light: 0xEFE5D0, dark: 0x1B1510)
    static let groceriesSurface = groceriesColor(light: 0xFAF6ED, dark: 0x241B14)
    static let groceriesRaised = groceriesColor(light: 0xFFFDF7, dark: 0x31261C)
    static let groceriesOverlay = groceriesColor(light: 0xFFFFFF, dark: 0x4B4238)
    static let groceriesBorder = groceriesColor(light: 0xD7D1C3, dark: 0x4B4238)
    static let groceriesHairline = groceriesColor(light: 0xB4AB9A, dark: 0x474039)
    static let groceriesControl = groceriesColor(light: 0x31261C, dark: 0x928D83)
    static let groceriesText = groceriesColor(light: 0x1B1510, dark: 0xF5EEE0)
    static let groceriesTextMuted = groceriesColor(light: 0x6B6259, dark: 0xB5ACA4)
    static let groceriesPrimary = groceriesColor(light: 0x2D6F4F, dark: 0x2D6F4F)
    static let groceriesPrimaryHover = groceriesColor(light: 0x2A674A, dark: 0x2A674A)
    static let groceriesPrimaryActive = groceriesColor(light: 0x265D43, dark: 0x265D43)
    static let groceriesOnPrimary = Color(red: 0xF5 / 255, green: 0xEE / 255, blue: 0xE0 / 255)
    static let groceriesAccentText = groceriesColor(light: 0xC80024, dark: 0xF82B34)
    static let groceriesDanger = groceriesColor(light: 0xC80024, dark: 0xF82B34)
    static let groceriesSuccess = groceriesColor(light: 0x2D6F4F, dark: 0x7CC7A1)
    static let groceriesWarning = groceriesColor(light: 0x825C00, dark: 0xE3B45E)
    static let groceriesInfo = groceriesColor(light: 0x1B6394, dark: 0x7AA7D1)
    static let groceriesFocus = groceriesColor(light: 0xC80024, dark: 0xF82B34)
}

extension Font {
    static func groceriesDisplay(_ size: CGFloat, weight: Font.Weight = .bold) -> Font {
        .custom("League Spartan", size: size).weight(weight)
    }

    static func groceriesBody(_ size: CGFloat, weight: Font.Weight = .regular) -> Font {
        .custom("IBM Plex Sans", size: size).weight(weight)
    }
}
