// Native AppIntent that adds an item to the user's persisted grocery list. It
// calls the Rust core directly through the generated DemoFFI Swift bindings
// (built into DemoFFI.xcframework by scripts/build-ios-ffi.sh), without going
// through Compose.
//
// The app (Compose/KMP, mobile/shared/.../ui/GroceriesStorage.ios.kt) and this
// extension share state through the App Group container
// `group.com.example.demokit`: `groceries-invite.txt` when the list is shared
// with a partner, `groceries-snapshot.bin` for the CRDT snapshot. The intent
// reads both, applies the add, and writes the snapshot back so the phone picks
// it up.
//
// Known limitation: the running app holds its in-memory `GroceryAppSession`, so
// it sees an intent's change only through anchor sync (shared-list mode) or on
// its next launch; a foreground reload/merge is out of scope.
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

    /// Must match the App Group declared in App/Demo.entitlements,
    /// Intents/DemoIntents.entitlements and GroceriesStorage.ios.kt.
    private static let appGroupIdentifier = "group.com.example.demokit"
    private static let snapshotFileName = "groceries-snapshot.bin"
    private static let inviteFileName = "groceries-invite.txt"

    /// A shared-list app joins the anchor in the background right after it
    /// opens; give its auto-connect loop a brief moment to connect and push the
    /// delta before exporting the snapshot and shutting sync down. AppIntents
    /// are time-bounded, so this stays short.
    private static let syncWindow: UInt64 = 1_500_000_000

    @Parameter(title: "Item")
    var itemName: String

    init() {}

    init(itemName: String) {
        self.itemName = itemName
    }

    func perform() async throws -> some IntentResult & ProvidesDialog {
        let trimmed = itemName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return .result(dialog: "Type an item name to add it to groceries.")
        }

        do {
            let app = try Self.openGroceryApp()
            try app.addItem(name: trimmed)
            // Only a shared-list app syncs; a local-only list needs no wait.
            if app.isSyncing() {
                try? await Task.sleep(nanoseconds: Self.syncWindow)
            }
            let snapshot = try app.snapshotBytes()
            try Self.writeSnapshot(snapshot)
            let count = try app.listItems().count
            try? app.stopSync()
            return .result(dialog: "Added \(trimmed) to groceries. \(count) items on the list.")
        } catch {
            return .result(dialog: "Could not add \(trimmed) to groceries: \(Self.message(for: error)).")
        }
    }

    /// Opens the same list the app shows: a shared list when an invite is
    /// saved, otherwise the local-only list, both seeded from the shared
    /// snapshot.
    private static func openGroceryApp() throws -> GroceryApp {
        let container = try containerURL()
        let snapshot = try? Data(contentsOf: container.appendingPathComponent(snapshotFileName))
        if let invite = readInvite(in: container) {
            return try openSharedListGroceryApp(inviteCode: invite, snapshot: snapshot)
        }
        return try openLocalGroceryApp(snapshot: snapshot)
    }

    private static func containerURL() throws -> URL {
        // Without the App Group entitlement there is nowhere shared to read
        // from or write to; fail rather than adding to a throwaway list.
        guard
            let container = FileManager.default.containerURL(
                forSecurityApplicationGroupIdentifier: appGroupIdentifier)
        else {
            throw IntentStorageError.appGroupUnavailable
        }
        return container
    }

    private static func readInvite(in container: URL) -> String? {
        let url = container.appendingPathComponent(inviteFileName)
        guard let text = try? String(contentsOf: url, encoding: .utf8) else { return nil }
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    private static func writeSnapshot(_ snapshot: Data) throws {
        let container = try containerURL()
        try snapshot.write(
            to: container.appendingPathComponent(snapshotFileName), options: .atomic)
    }

    /// FFI errors describe themselves through `String(reflecting:)`, which is
    /// too noisy for a dialog; unwrap the short reason the Rust core carries.
    private static func message(for error: Error) -> String {
        if let error = error as? GroceryError {
            switch error {
            case let .Domain(reason), let .Store(reason), let .Transport(reason),
                let .InvalidTicket(reason), let .InvalidInvite(reason):
                return reason
            }
        }
        return error.localizedDescription
    }
}

/// Failures raised by the intent itself rather than the Rust core.
private enum IntentStorageError: LocalizedError {
    case appGroupUnavailable

    var errorDescription: String? {
        "the shared grocery storage is unavailable"
    }
}
