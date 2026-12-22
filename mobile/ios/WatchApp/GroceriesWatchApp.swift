// Native watchOS app for the shared grocery list.
//
// watchOS blocks low-level networking for ordinary apps (TN3135), so the watch
// cannot run the Rust core's iroh transport itself. Instead the phone owns the
// shared replica (synced with the partner's phone) and mirrors it here over
// WatchConnectivity; add and check-off actions travel back to the phone, which
// applies them to the shared Loro list.

import SwiftUI
import WatchConnectivity

@main
struct GroceriesWatchApp: App {
    var body: some Scene {
        WindowGroup {
            WatchRoot()
        }
    }
}

/// One row of the shared list as sent by the phone.
struct WatchItem: Codable, Identifiable {
    let id: String
    let name: String
    let checked: Bool
    let order: Int
}

private struct WatchPayload: Codable {
    let items: [WatchItem]
}

/// Mirrors the phone's shared list over WatchConnectivity.
final class WatchListModel: NSObject, ObservableObject {
    @Published var items: [WatchItem] = []
    @Published var status: String?
    @Published var reachable = false

    func start() {
        guard WCSession.isSupported() else {
            status = "WatchConnectivity unavailable"
            return
        }
        let session = WCSession.default
        session.delegate = self
        session.activate()
        apply(session.receivedApplicationContext)
        refresh()
    }

    func refresh() {
        let session = WCSession.default
        guard session.isReachable else { return }
        session.sendMessage(
            ["command": "list"],
            replyHandler: { [weak self] reply in
                DispatchQueue.main.async { self?.apply(reply) }
            },
            errorHandler: { _ in }
        )
    }

    func addItem(_ name: String) {
        send(["command": "add", "name": name])
    }

    func toggle(_ item: WatchItem) {
        send(["command": "toggle", "id": item.id])
    }

    private func send(_ message: [String: Any]) {
        let session = WCSession.default
        if session.isReachable {
            session.sendMessage(
                message,
                replyHandler: { [weak self] reply in
                    DispatchQueue.main.async { self?.apply(reply) }
                },
                errorHandler: { [weak self] _ in
                    DispatchQueue.main.async { self?.status = "Phone unreachable" }
                }
            )
        } else {
            // Queued and delivered when the phone is next reachable.
            session.transferUserInfo(message)
            status = "Will send when the phone is nearby"
        }
    }

    private func apply(_ context: [String: Any]) {
        if let error = context["error"] as? String {
            status = error
        }
        if let json = context["itemsJson"] as? String,
           let data = json.data(using: .utf8),
           let payload = try? JSONDecoder().decode(WatchPayload.self, from: data) {
            items = payload.items.sorted { $0.order < $1.order }
        }
    }
}

extension WatchListModel: WCSessionDelegate {
    func session(
        _ session: WCSession,
        activationDidCompleteWith activationState: WCSessionActivationState,
        error: Error?
    ) {
        DispatchQueue.main.async {
            self.reachable = session.isReachable
            self.apply(session.receivedApplicationContext)
        }
        refresh()
    }

    func session(_ session: WCSession, didReceiveApplicationContext applicationContext: [String: Any]) {
        DispatchQueue.main.async { self.apply(applicationContext) }
    }

    func session(_ session: WCSession, didReceiveUserInfo userInfo: [String: Any] = [:]) {
        DispatchQueue.main.async { self.apply(userInfo) }
    }

    func sessionReachabilityDidChange(_ session: WCSession) {
        DispatchQueue.main.async {
            self.reachable = session.isReachable
            if session.isReachable { self.refresh() }
        }
    }
}

private struct WatchRoot: View {
    @StateObject private var model = WatchListModel()
    @State private var newItem = ""

    var body: some View {
        VStack(spacing: 6) {
            Text("groceries")
                .font(.system(size: 22, weight: .bold))
            HStack {
                TextField("Add item", text: $newItem)
                Button("Add") {
                    let name = newItem
                    newItem = ""
                    model.addItem(name)
                }
                .disabled(newItem.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
            if let status = model.status {
                Text(status)
                    .font(.system(size: 12))
                    .foregroundStyle(.orange)
            }
            if model.items.isEmpty {
                Text(model.reachable ? "Your list is empty." : "Waiting for the phone")
                    .font(.system(size: 13))
                    .foregroundStyle(.secondary)
            } else {
                List(model.items) { item in
                    Button {
                        model.toggle(item)
                    } label: {
                        HStack {
                            Image(systemName: item.checked ? "checkmark.square" : "square")
                            Text(item.name)
                                .strikethrough(item.checked)
                        }
                    }
                }
            }
        }
        .padding()
        .onAppear { model.start() }
    }
}
