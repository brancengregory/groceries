// Optional native watchOS stub. It calls the Rust core directly through the
// generated DemoFFI Swift bindings, without going through Compose.
//
// Building this target on macOS requires adding the watchOS Rust targets
// (for example aarch64-apple-watchos, arm64_32-apple-watchos and
// aarch64-apple-watchos-sim) and a watchOS slice in DemoFFI.xcframework.
// It is intentionally excluded from mobile/ios/project.yml by default.

import DemoFFI
import SwiftUI

@main
struct DemoWatchApp: App {
    var body: some Scene {
        WindowGroup {
            WatchRoot()
        }
    }
}

private struct WatchRoot: View {
    @State private var app = GroceryApp()
    @State private var items: [GroceryItemRecord] = []
    @State private var newItem = ""
    @State private var errorMessage: String?

    var body: some View {
        VStack(spacing: 6.8) {
            Text("groceries")
                .font(.groceriesDisplay(25))
                .foregroundStyle(Color.groceriesText)
            HStack {
                TextField("Add item", text: $newItem)
                    .font(.groceriesBody(16))
                    .foregroundStyle(Color.groceriesText)
                Button("Add") {
                    addItem()
                }
                .font(.groceriesBody(16, weight: .semibold))
                .foregroundStyle(Color.groceriesOnPrimary)
                .background(Color.groceriesPrimary)
                .clipShape(RoundedRectangle(cornerRadius: 2))
            }
            if let errorMessage {
                Text(errorMessage)
                    .font(.groceriesBody(12.8))
                    .foregroundStyle(Color.groceriesDanger)
            }
            List(items, id: \.id) { item in
                Button {
                    toggle(item)
                } label: {
                    HStack {
                        Image(systemName: item.checked ? "checkmark.square" : "square")
                        Text(item.name)
                            .font(.groceriesBody(16, weight: .medium))
                            .strikethrough(item.checked)
                    }
                    .foregroundStyle(item.checked ? Color.groceriesTextMuted : Color.groceriesText)
                }
                .listRowBackground(Color.groceriesRaised)
            }
        }
        .padding(13.6)
        .background(Color.groceriesBg)
        .onAppear {
            refresh()
        }
    }

    private func addItem() {
        do {
            try app.addItem(name: newItem)
            newItem = ""
            refresh()
        } catch {
            errorMessage = "Could not add item"
        }
    }

    private func toggle(_ item: GroceryItemRecord) {
        do {
            try app.toggleChecked(id: item.id)
            refresh()
        } catch {
            errorMessage = "Could not update item"
        }
    }

    private func refresh() {
        do {
            items = try app.listItems().sorted { $0.order < $1.order }
            errorMessage = nil
        } catch {
            errorMessage = "Groceries core unavailable"
        }
    }
}
