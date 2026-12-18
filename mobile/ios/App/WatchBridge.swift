import Foundation
import Shared
import WatchConnectivity

/// Mirrors the phone's shared grocery list to the Apple Watch.
///
/// watchOS blocks the low-level sockets iroh needs for ordinary apps (TN3135),
/// so the watch cannot join the swarm as a peer. The phone owns the shared
/// replica (`GroceryAppSession`, synced with the partner's phone over iroh) and
/// this bridge relays the list to the watch and applies the add/check-off
/// commands the watch sends back.
final class WatchBridge: NSObject, ObservableObject {
    static let shared = WatchBridge()

    private var lastPushedJSON: String?
    private var pollTimer: Timer?

    /// Call once from the app entry point. Safe to call more than once.
    func start() {
        guard WCSession.isSupported() else { return }
        WCSession.default.delegate = self
        WCSession.default.activate()
        pushItemsIfChanged()
        startPolling()
    }

    /// The phone's list changes on local edits and on peer sync, and
    /// `GroceryAppSession`'s listener slot already belongs to the Compose
    /// view model, so watch fresh state by comparing cheap local reads.
    private func startPolling() {
        guard pollTimer == nil else { return }
        pollTimer =
            Timer.scheduledTimer(withTimeInterval: 2.0, repeats: true) { [weak self] _ in
                self?.pushItemsIfChanged()
            }
    }

    private func pushItemsIfChanged() {
        let json = WatchBridgeKt.watchItemsJson()
        guard json != lastPushedJSON else { return }
        let session = WCSession.default
        guard session.activationState == .activated else { return }
        lastPushedJSON = json
        try? session.updateApplicationContext(["itemsJson": json])
    }

    private func replyPayload(error: String? = nil) -> [String: Any] {
        let json = WatchBridgeKt.watchItemsJson()
        lastPushedJSON = json
        if let error {
            return ["itemsJson": json, "error": error]
        }
        return ["itemsJson": json]
    }

    private func apply(_ message: [String: Any]) -> [String: Any] {
        switch message["command"] as? String {
        case "add":
            guard let name = message["name"] as? String else { return replyPayload() }
            return replyPayload(error: WatchBridgeKt.watchAddItem(name: name))
        case "toggle":
            guard let id = message["id"] as? String else { return replyPayload() }
            return replyPayload(error: WatchBridgeKt.watchToggleChecked(id: id))
        default:
            return replyPayload()
        }
    }
}

extension WatchBridge: WCSessionDelegate {
    func session(
        _ session: WCSession,
        activationDidCompleteWith activationState: WCSessionActivationState,
        error: Error?
    ) {
        if activationState == .activated {
            pushItemsIfChanged()
        }
    }

    func sessionDidBecomeInactive(_ session: WCSession) {}

    func sessionDidDeactivate(_ session: WCSession) {
        session.activate()
    }

    func session(
        _ session: WCSession,
        didReceiveMessage message: [String: Any],
        replyHandler: @escaping ([String: Any]) -> Void
    ) {
        replyHandler(apply(message))
    }

    func session(_ session: WCSession, didReceiveUserInfo userInfo: [String: Any] = [:]) {
        _ = apply(userInfo)
    }
}
