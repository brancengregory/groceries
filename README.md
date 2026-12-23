# groceries

A local-first, peer-to-peer CRDT grocery list with a hexagonal Rust workspace,
a GPUI desktop client, a Compose Multiplatform mobile client, a UniFFI
boundary, and a headless CLI peer.

## Layout

```text
.
├── Cargo.toml                 # workspace: domain, ports, adapters, ffi, desktop, cli
├── domain/                    # pure types: GroceryItem, GroceryCommand, DomainError
├── ports/                     # traits: GroceryStore, PeerSyncSession, SyncSessionFactory, P2PTransport
├── adapters/
│   └── src/
│       ├── lib.rs
│       ├── loro.rs            # LoroMovableList + LoroMap store, snapshots, version-vector deltas
│       └── iroh.rs            # iroh QUIC P2P transport with shareable host/join tickets
├── ffi/                       # UniFFI facade over the ports (GroceryApp, StoreListener)
├── desktop/                   # GPUI desktop client
├── cli/                       # Headless / persistent-snapshot peer
├── mobile/
│   ├── bindings/              # inherited OxiKT UniFFI binding module
│   ├── shared/                # KMP + Compose Multiplatform UI + GroceryViewModel
│   ├── android/               # thin Android shell
│   └── ios/                   # thin iOS shell, WatchApp/ and in-app Siri/App Intents
├── scripts/                   # inherited UniFFI build scripts (leave untouched)
├── flake.nix / flake.lock     # inherited devShells (leave untouched)
└── HANDOFF.md                 # handoff work plan
```

## Architecture

- `domain` has no dependencies. It owns `GroceryItem`, `GroceryCommand`, and
  `DomainError`. `GroceryCommand::Add` carries a caller-generated id so the
  domain stays deterministic; ids are generated at the FFI/application edge.
- `ports` depends only on `domain` and `async-trait`. It owns `GroceryStore`,
  `PeerSyncSession`, `P2PTransport`, and `SyncSessionFactory`. CRDT snapshots,
  deltas, version vectors, tickets, and frames are opaque newtypes, so no Loro
  or iroh type crosses the boundary.
- `adapters/src/loro.rs` implements `LoroGroceryStore` with a
  `LoroMovableList` for deterministic ordering and a `LoroMap` for item fields,
  plus atomic snapshot files and version-vector delta export/import.
- `adapters/src/iroh.rs` implements `IrohTransport` and
  `IrohTransportFactory` with length-prefixed binary frames over a
  bidirectional QUIC stream. Tickets carry a `groceries-ticket-v1:` prefix.
  `IrohTransport::local()` is an offline loopback mode for tests.
- `ffi` exposes the thread-safe `GroceryApp` controller, `GroceryItemRecord`,
  the `StoreListener` callback interface, and `GroceryError` over UniFFI. It
  exchanges full deltas on connect and incremental deltas on local changes, and
  notifies listeners for both local and remote edits.
- `desktop` is a GPUI client with add/toggle/reorder/remove controls and a
  Host/Join ticket bar, subscribing to `StoreListener` updates.
- `cli` (`groceries`) provides `host`, `join <ticket>`, one-shot
  `add`/`toggle`/`move`/`remove`/`list`, and a mobile-friendly `serve` web UI
  (`groceries serve --bind 0.0.0.0 --port 8899`) backed by a persistent Loro
  snapshot (`--data-file`, or `GROCERIES_SNAPSHOT`). The web UI ships a favicon
  and is installable as a PWA (web app manifest, embedded icons, and a
  service worker at `/sw.js` that precaches the app shell for offline use).
- `mobile/shared` provides `GroceryViewModel` (`StateFlow<List<GroceryItemRecord>>`)
  and the shared Compose Multiplatform UI wired to `GroceryApp` and
  `StoreListener`.

## Design system

Groceries mirrors the shared `design-system` tokens (`tokens.css` is the source
of truth): Paper (light) is the default, Lamplight (dark) follows the system
appearance or an in-app Auto / Light / Dark override, and green (555 C) is the
app primary with tonal hover/active mixes. Corners are 0px, spacing is the 4px
grid, elevation is hard-edged (ledge / halo, no blurred shadows), and statuses
are dot plus label:

- `desktop/src/theme.rs` — GPUI Paper/Lamplight palettes, 0px radii, 4px
  spacing grid, 15px type scale, hard-edge shadows, 2px focus ring, motion
  easing, and bundled League Spartan / IBM Plex Sans fonts under
  `desktop/assets/fonts/`.
- `mobile/shared/src/commonMain/kotlin/ui/GroceriesTheme.kt` and
  `PlatformFonts*.kt` — Compose Paper/Lamplight palette, system + manual theme
  override, 0dp corners, 4px spacing grid, and bundled fonts in
  `mobile/shared/src/androidMain/res/font/`.
- `mobile/ios/App/Theme.swift` — SwiftUI color/font mirror; fonts are bundled
  under `mobile/ios/Resources/Fonts/` and registered in `Info.plist`.
- `cli/static/design-system/` + `cli/static/app.css` — web UI links the copied
  `tokens.css`, served bundled woff2 fonts, and layers the green primary,
  boxed inputs, ledge buttons, halo primary, and dot statuses on top.
- `cli/static/icons/` — favicon and PWA icon masters (SVG) plus rasterised
  ICO/PNG assets embedded into the `serve` binary; see
  `cli/static/icons/README.md` for regeneration commands.

## Installing the web UI as a PWA

Browsers only register a service worker (and offer to install the app) in a
secure context. `groceries serve` speaks plain HTTP, so `http://localhost:8899`
works for local testing, but a LAN address such as `http://192.168.1.20:8899`
loads the site without service-worker registration or an install prompt. To
install on Android or any remote device, put HTTPS in front of `serve` (for
example `tailscale serve` or a reverse proxy) and open the HTTPS URL. `serve`
itself has no TLS flags.

## Android AppFunctions

The native Android app exposes the shared list to Android's intelligence system
through AppFunctions (`androidx.appfunctions` + KSP), targeting Android 16+
(API 36+):

- `addGroceryItems(items)` adds item names to the shared list.
- `listGroceries()` returns the current list and checked state.
- `checkOffGroceryItem(itemName)` checks off an existing item by name.

Generated KSP assets `assets/groceries_app_functions.xml` and
`assets/app_functions_schema.xsd` are packaged in the debug APK. On a supported
device:

```console
adb install -r mobile/android/build/outputs/apk/debug/android-debug.apk
adb shell cmd app_function list-app-functions --package com.example.demokit
adb shell "cmd app_function execute-app-function \
  --package com.example.demokit \
  --function 'com.example.demokit.android.BaseGroceriesAppFunctionService#addGroceryItems' \
  --parameters '{\"items\":[\"milk\"]}'"
```

Testing with Gemini additionally requires the Connected Apps Platform developer
preview and a Play app bundle on a testing track; the open-source AppFunctions
testing agent can be used locally without Play.

## iOS Siri / App Intents

The iOS app target (`Groceries`) declares Swift App Intents in
`mobile/ios/App/AddGroceryItemIntent.swift` plus a `GroceriesShortcuts`
`AppShortcutsProvider` (`mobile/ios/App/GroceriesShortcuts.swift`) so Siri can
edit the list without any shortcut setup:

- `AddGroceryItemIntent` — adds an item ("Add apples to groceries").
- `CheckOffGroceryItemIntent` — checks off an item by name ("Check off milk in groceries").

The intents live in the main app target because App Shortcuts can only be
declared there, and intents declared in the app run in its process. They call
Kotlin helpers in `mobile/shared/src/iosMain/kotlin/ui/SiriIntentsBridge.kt`
that mutate the live `GroceryAppSession`; the Compose `GroceryViewModel`'s
`StoreListener` persists the snapshot and refreshes the list immediately, so
there is no App Group container, no extension target, and no second Rust core.
The watch companion (`GroceriesWatchApp`) stays a pure SwiftUI shell that
mirrors the phone's list over WatchConnectivity.

The Xcode project is generated with `xcodegen --spec mobile/ios/project.yml`
into `mobile/ios/Groceries.xcodeproj`, with schemes `Groceries` (iOS) and
`GroceriesWatchApp` (watchOS). The KMP `Shared` framework pulls in the Rust core
through OxiKT's cargo integration; the app no longer links `DemoFFI.xcframework`.

## Testing on iPhone + Apple Watch

TestFlight builds come from `.github/workflows/release-ios.yml`, which archives
the iOS app on GitHub's arm64 macOS runner, signs it, and uploads it to App
Store Connect. It requires a paid Apple Developer Program membership and an
App Store Connect app record for `com.example.demokit`; a free Apple ID cannot
sign a TestFlight build. The secrets it expects are listed in
`docs/ios-release.md`.

Trigger a build by pushing a `v*` tag or from the Actions tab (Run workflow,
optional build number). Once Apple has processed the upload, testers install
the build from TestFlight. The watch app is embedded in the iPhone app and is
installed from the iPhone **Watch** app, not from TestFlight on its own.

`docs/ios-release.md` covers the one-time App Store Connect setup, how to
produce each secret, tester steps, and the watch app requirement (watchOS 10+, a
paired Apple Watch).

## Inherited shell notes

- `flake.nix`, `flake.lock`, `scripts/build-ffi.sh`,
  `scripts/build-ios-ffi.sh`, and `scripts/xcode-build-ffi.sh` are inherited
  verbatim and must not be edited for application work. The FFI library name
  (`demo_ffi`), Swift module names (`DemoFFI` / `DemoFFIFFI`), and mobile
  package/bundle identifiers (`com.example.demokit`) are kept matching those
  scripts. Display names and user-facing copy say **groceries**.
- Enter the inherited toolchain with `nix develop` (desktop/tests) or
  `nix develop .#mobile` (Kotlin/Android/Gradle). `cargo` is not on the bare
  host PATH.

## Verification

```console
$ nix develop
$ CARGO_BUILD_JOBS=-1 cargo test --workspace -- --test-threads=1
$ CARGO_BUILD_JOBS=-1 cargo build -p desktop
$ SKIP_KOTLIN=1 ./scripts/build-ffi.sh

$ nix develop .#mobile
$ cd mobile
$ ./gradlew --no-daemon :bindings:buildBindings
$ ./gradlew --no-daemon :bindings:testAndroidHostTest :android:assembleDebug
```

Desktop window opening and iOS compilation require a graphical session and
macOS with Xcode respectively. The iOS CI build in
`.github/workflows/apple-watch.yml` generates `Groceries.xcodeproj` and builds
the `GroceriesWatchApp` and `Groceries` schemes with
`CODE_SIGNING_ALLOWED=NO`.
