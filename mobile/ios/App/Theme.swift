import SwiftUI
import UIKit

/// Native SwiftUI mirror of `design-system/tokens.css` (green primary).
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
    static let groceriesBg = groceriesColor(light: 0xEBE6DD, dark: 0x141312)
    static let groceriesSurface = groceriesColor(light: 0xF3EFE9, dark: 0x1F1D1A)
    static let groceriesRaised = groceriesColor(light: 0xF9F6F1, dark: 0x2D2A27)
    static let groceriesOverlay = groceriesColor(light: 0xFFFDF7, dark: 0x403C37)
    static let groceriesBorder = groceriesColor(light: 0xD4CDC3, dark: 0x49453F)
    static let groceriesText = groceriesColor(light: 0x141312, dark: 0xF6F1E9)
    static let groceriesTextMuted = groceriesColor(light: 0x5F5B55, dark: 0xB4AEA4)
    static let groceriesPrimary = groceriesColor(light: 0x2C7052, dark: 0x2F7D5B)
    static let groceriesPrimaryHover = groceriesColor(light: 0x458969, dark: 0x458969)
    static let groceriesOnPrimary = Color(red: 0xF6 / 255, green: 0xF1 / 255, blue: 0xE9 / 255)
    static let groceriesDanger = groceriesColor(light: 0xC1121F, dark: 0xE8564B)
    static let groceriesSuccess = groceriesColor(light: 0x286E50, dark: 0x5DB890)
    static let groceriesWarning = groceriesColor(light: 0x8A6414, dark: 0xE3B45E)
    static let groceriesInfo = groceriesColor(light: 0x2C5F8A, dark: 0x5B93C2)
}

extension Font {
    static func groceriesDisplay(_ size: CGFloat, weight: Font.Weight = .bold) -> Font {
        .custom("League Spartan", size: size).weight(weight)
    }

    static func groceriesBody(_ size: CGFloat, weight: Font.Weight = .regular) -> Font {
        .custom("IBM Plex Sans", size: size).weight(weight)
    }
}
