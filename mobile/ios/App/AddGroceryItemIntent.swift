// Native App Intents that Siri and Shortcuts invoke to edit the shared grocery
// list. They live in the Groceries app target: App Shortcuts
// (AppShortcutsProvider) can only be declared in the main app target, and
// intents declared there run in the app's process. That lets them mutate the
// live `GroceryAppSession` shared with the Compose UI — the view model's
// StoreListener persists the snapshot and refreshes the visible list at once,
// so there is no App Group snapshot handoff or second Rust instance.
//
// The item parameter is a `GroceryItemEntity` rather than a `String` because
// App Shortcut phrases only accept entity or enum parameters
// (mobile/ios/App/GroceryItemEntity.swift).
//
// Compiled as part of the Groceries target in mobile/ios/project.yml.

import AppIntents
import Foundation
import Shared

struct AddGroceryItemIntent: AppIntent {
    static let title: LocalizedStringResource = "Add Grocery Item"
    static let description = IntentDescription("Adds an item to the shared groceries list.")
    static let openAppWhenRun = false

    @Parameter(title: "Item")
    var item: GroceryItemEntity

    init() {}

    init(item: GroceryItemEntity) {
        self.item = item
    }

    static var parameterSummary: some ParameterSummary {
        Summary("Add \(\.$item) to groceries")
    }

    func perform() async throws -> some IntentResult & ProvidesDialog {
        let trimmed = item.name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return .result(dialog: "Type an item name to add it to groceries.")
        }
        if let error = SiriIntentsBridgeKt.siriAddItem(name: trimmed) {
            return .result(dialog: "Could not add \(trimmed) to groceries: \(error).")
        }
        return .result(
            dialog: "Added \(trimmed) to groceries. \(SiriIntentsBridgeKt.siriListSummary()).")
    }
}

struct CheckOffGroceryItemIntent: AppIntent {
    static let title: LocalizedStringResource = "Check Off Grocery Item"
    static let description = IntentDescription("Checks off an item on the shared groceries list.")
    static let openAppWhenRun = false

    @Parameter(title: "Item")
    var item: GroceryItemEntity

    init() {}

    init(item: GroceryItemEntity) {
        self.item = item
    }

    static var parameterSummary: some ParameterSummary {
        Summary("Check off \(\.$item) in groceries")
    }

    func perform() async throws -> some IntentResult & ProvidesDialog {
        let trimmed = item.name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return .result(dialog: "Type an item name to check off in groceries.")
        }
        if let error = SiriIntentsBridgeKt.siriCheckOffItem(name: trimmed) {
            return .result(dialog: "Could not check off \(trimmed) in groceries: \(error).")
        }
        return .result(
            dialog: "Checked off \(trimmed) in groceries. \(SiriIntentsBridgeKt.siriListSummary()).")
    }
}
