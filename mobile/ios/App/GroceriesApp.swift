import Shared
import SwiftUI

@main
struct GroceriesApp: App {
    @AppStorage("groceries-theme") private var themeMode = "system"

    private var preferredScheme: ColorScheme? {
        GroceriesThemeMode(rawValue: themeMode.lowercased())?.colorScheme
    }

    var body: some Scene {
        WindowGroup {
            ComposeRoot()
                .ignoresSafeArea()
                .preferredColorScheme(preferredScheme)
                .onAppear { WatchBridge.shared.start() }
        }
    }
}

/// Thin SwiftUI host for the Compose Multiplatform `App()` exported by `MainViewController.kt`.
private struct ComposeRoot: UIViewControllerRepresentable {
    func makeUIViewController(context: Context) -> UIViewController {
        MainViewControllerKt.mainViewController()
    }

    func updateUIViewController(_ controller: UIViewController, context: Context) {}
}
