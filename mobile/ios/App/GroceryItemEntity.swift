// App Entity for the Siri/App Intents item parameter.
//
// App Shortcut phrases interpolate a parameter (`Add \(\.$item) to
// \(.applicationName)`), and the AppIntents metadata processor only accepts
// `AppEntity` or `AppEnum` there — a `String` parameter fails the build with
// "Invalid parameter type". The query below therefore also hands back a
// synthesized entity for a name that is not on the list yet, which is what
// keeps the add phrase free-form ("add apples to groceries").
//
// Compiled as part of the Groceries target in mobile/ios/project.yml.

import AppIntents
import Foundation
import Shared

/// A grocery list item as Siri and Shortcuts see it. `id` is the item's id from
/// the shared list, or the trimmed free-form name when the item is not on the
/// list yet (see `GroceryItemQuery`).
struct GroceryItemEntity: AppEntity, Hashable {
    let id: String
    let name: String

    static let typeDisplayRepresentation = TypeDisplayRepresentation(name: "Grocery Item")
    static let defaultQuery = GroceryItemQuery()

    var displayRepresentation: DisplayRepresentation {
        DisplayRepresentation(title: "\(name)")
    }
}

/// One row of `WatchBridgeKt.watchItemsJson()`; only the fields the query needs
/// are decoded, and the Kotlin side already sorts by `order`.
private struct GroceryListPayload: Decodable {
    let items: [GroceryListRow]
}

private struct GroceryListRow: Decodable {
    let id: String
    let name: String
}

extension GroceryItemEntity {
    /// Reads the live shared list through the same JSON the watch mirror uses,
    /// so the query needs no second Kotlin API and sees in-app edits right away.
    static func liveItems() -> [GroceryItemEntity] {
        guard
            let data = WatchBridgeKt.watchItemsJson().data(using: .utf8),
            let payload = try? JSONDecoder().decode(GroceryListPayload.self, from: data)
        else {
            return []
        }
        return payload.items.map { GroceryItemEntity(id: $0.id, name: $0.name) }
    }
}

/// Resolves the item parameter against the live list.
struct GroceryItemQuery: EntityStringQuery {
    func entities(for identifiers: [String]) async throws -> [GroceryItemEntity] {
        let items = GroceryItemEntity.liveItems()
        return identifiers.compactMap { identifier in
            if let match = items.first(where: { $0.id == identifier }) {
                return match
            }
            // The system can re-resolve a parameter by identifier after
            // `entities(matching:)`; a synthesized free-form name has to
            // round-trip or "add apples" fails before the intent runs. Real
            // item ids are UUIDs (generated in ffi/src/lib.rs), so an unknown
            // UUID is an item that left the list and stays unresolved rather
            // than coming back as a bogus item named after the id.
            if UUID(uuidString: identifier) != nil {
                return nil
            }
            let name = identifier.trimmingCharacters(in: .whitespacesAndNewlines)
            return name.isEmpty ? nil : GroceryItemEntity(id: name, name: name)
        }
    }

    func entities(matching string: String) async throws -> [GroceryItemEntity] {
        let trimmed = string.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return [] }

        let items = GroceryItemEntity.liveItems()
        let exact = items.filter { $0.name.compare(trimmed, options: .caseInsensitive) == .orderedSame }
        let partial = items.filter {
            $0.name.compare(trimmed, options: .caseInsensitive) != .orderedSame
                && $0.name.range(of: trimmed, options: .caseInsensitive) != nil
        }
        // Exact matches first so check-off lands on the real item, and no
        // synthesized duplicate of a name that is already on the list (that
        // would make Siri ask "milk or milk?").
        if !exact.isEmpty {
            return exact + partial
        }
        return partial + [GroceryItemEntity(id: trimmed, name: trimmed)]
    }

    func suggestedEntities() async throws -> [GroceryItemEntity] {
        GroceryItemEntity.liveItems()
    }
}
