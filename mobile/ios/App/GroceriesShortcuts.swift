import AppIntents

/// Zero-setup Siri phrases for the grocery intents. Apple requires every phrase
/// to include `\(.applicationName)` (the app's display name, "groceries").
/// Declared in the app target because App Shortcuts only register from there.
struct GroceriesShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: AddGroceryItemIntent(),
            phrases: [
                "Add \(\.$itemName) to \(.applicationName)",
                "Add \(\.$itemName) to my \(.applicationName) list",
                "Put \(\.$itemName) on my \(.applicationName) list",
            ],
            shortTitle: "Add to groceries",
            systemImageName: "cart.badge.plus"
        )
        AppShortcut(
            intent: CheckOffGroceryItemIntent(),
            phrases: [
                "Check off \(\.$itemName) in \(.applicationName)",
                "Check off \(\.$itemName) on my \(.applicationName) list",
            ],
            shortTitle: "Check off in groceries",
            systemImageName: "checkmark.circle"
        )
    }
}
