import AppIntents

/// Zero-setup Siri phrases for the grocery intents. Apple requires every phrase
/// to include `\(.applicationName)` (the app's display name, "groceries").
/// Declared in the app target because App Shortcuts only register from there.
/// The interpolated `\.$item` has to be an App Entity parameter, not a String.
struct GroceriesShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: AddGroceryItemIntent(),
            phrases: [
                "Add \(\.$item) to \(.applicationName)",
                "Add \(\.$item) to my \(.applicationName) list",
                "Put \(\.$item) on my \(.applicationName) list",
            ],
            shortTitle: "Add to groceries",
            systemImageName: "cart.badge.plus"
        )
        AppShortcut(
            intent: CheckOffGroceryItemIntent(),
            phrases: [
                "Check off \(\.$item) in \(.applicationName)",
                "Check off \(\.$item) on my \(.applicationName) list",
            ],
            shortTitle: "Check off in groceries",
            systemImageName: "checkmark.circle"
        )
    }
}
