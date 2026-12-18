// Optional native AppIntents stub. It calls the Rust core directly through the
// generated DemoFFI Swift bindings (built into DemoFFI.xcframework by
// scripts/build-ios-ffi.sh), without going through Compose.
//
// Not included in the default XcodeGen target so the base app builds without
// AppIntents/XcodeGen extra configuration. Add this file and
// build/ios/bindings/DemoFFI.swift to a target to enable it.

import AppIntents
import DemoFFI
import Foundation

struct AddGroceryItemIntent: AppIntent {
    static let title: LocalizedStringResource = "Add Grocery Item"
    static let description = IntentDescription("Adds an item to the shared groceries list.")

    @Parameter(title: "Item")
    var itemName: String

    init() {}

    init(itemName: String) {
        self.itemName = itemName
    }

    func perform() async throws -> some IntentResult & ProvidesDialog {
        let app = GroceryApp()
        let trimmed = itemName.trimmingCharacters(in: .whitespacesAndNewlines)
        try app.addItem(name: trimmed)
        let count = try app.listItems().count
        return .result(dialog: "Added \(trimmed) to groceries. \(count) items on the list.")
    }
}
