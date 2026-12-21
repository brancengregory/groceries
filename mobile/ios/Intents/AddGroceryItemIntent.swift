// Native AppIntent stub. It calls the Rust core directly through the
// generated DemoFFI Swift bindings (built into DemoFFI.xcframework by
// scripts/build-ios-ffi.sh), without going through Compose.
//
// Compiled as part of the DemoIntents target in mobile/ios/project.yml, which
// also compiles build/ios/bindings/DemoFFI.swift directly into the module (so
// the generated API is visible without an import). Built by
// .github/workflows/apple-watch.yml.

import AppIntents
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
