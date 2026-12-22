# Handoff Work Plan: Forking the Shell into the P2P CRDT Grocery List App

> **Scaffold state when this session starts**
>
> - Fresh `groceries` git repo on `main`, forked from `demo-crossplatform-rust`
>   with the demo build artifacts excluded and `core/` removed.
> - Phase 1 workspace setup and contract lock are done: root `Cargo.toml` lists
>   `domain`, `ports`, `adapters`, `ffi`, `desktop`, and `cli`; `domain/` and
>   `ports/` compile and have unit tests.
> - `adapters/src/loro.rs`, `adapters/src/iroh.rs`, `ffi/`, `desktop/`, `cli/`,
>   and the inherited `mobile/` UI are placeholders awaiting Phases 2 and 3.
> - `flake.nix`, `flake.lock`, and `scripts/*` are inherited verbatim and must
>   stay untouched. Because the scripts hardcode the FFI artifact names, keep
>   `ffi`'s library name `demo_ffi`, Swift modules `DemoFFI` / `DemoFFIFFI`,
>   and the Kotlin package `com.example.demokit` unless the scripts can stay
>   working without edits. User-facing names/copy should say **groceries**.
> - No commits have been made (hardware-token signing is manual); the working
>   tree is the handoff point.

## 1. Objective & Architecture
Fork the working cross-platform Hello World shell (core + ffi via UniFFI + desktop in GPUI + mobile in Kotlin/Compose Multiplatform) and replace the placeholder counter with a local-first, P2P CRDT grocery list application using a hexagonal (ports-and-adapters) workspace:
 * Domain & Ports: Pure Rust domain types (GroceryItem, GroceryCommand, DomainError) and CRDT/transport-agnostic traits (GroceryStore, PeerSyncSession, SyncSessionFactory, P2PTransport).
 * Adapters: Unprefixed adapter modules (loro.rs using LoroMovableList + LoroMap, and iroh.rs for QUIC P2P host/join tickets).
 * FFI Boundary: A single async/thread-safe GroceryApp controller exposed via UniFFI so neither loro nor iroh types leak into Kotlin or Swift.
 * UI Surfaces:
   * Desktop (desktop/): GPUI window subscribing to store updates.
   * Mobile (mobile/shared/src/commonMain/kotlin/ui/): Shared Compose Multiplatform screens hosted by thin android/ and ios/ shells.
   * iOS App (mobile/ios/): Native SwiftUI shell, Swift AppIntents in the main app target (driven through the shared KMP session), and a WatchApp stub.
> Important Constraint for Agents: Do not touch the flake.nix / devShell toolchain or the existing UniFFI build scripts unless a new crate requires a workspace member entry. Keep loro.rs and iroh.rs isolated inside adapters/ with zero feature flags.
> 
## 2. Target Workspace Layout
.
├── Cargo.toml                 # Workspace: domain, ports, adapters, ffi, desktop, cli
├── domain/                    # Pure types: GroceryItem, GroceryCommand, DomainError
├── ports/                     # Traits: GroceryStore, PeerSyncSession, SyncSessionFactory, P2PTransport
├── adapters/
│   └── src/
│       ├── lib.rs
│       ├── loro.rs            # Loro CRDT store (LoroMovableList + LoroMap) + delta sync
│       └── iroh.rs            # iroh QUIC P2P transport (host/join tickets)
├── ffi/                       # UniFFI facade wrapping GroceryStore + PeerSyncSession
├── desktop/                   # GPUI desktop client
├── cli/                       # Optional headless/ratatui peer for testing & server hosting
└── mobile/
    ├── shared/                # KMP + Compose Multiplatform (App.kt, StateFlow ViewModel)
    ├── android/               # Thin Android shell (loads .so + embeds App())
    └── ios/                   # Thin iOS shell (App/ with in-app App Intents, WatchApp/ stub)

## 3. Parallel Execution Plan (Subagent Delegation)
Execute Phase 1 sequentially to lock down the contracts. Once Phase 1 compiles, spawn the Phase 2 subagents in parallel, followed by Phase 3 subagents in parallel.
### Phase 1: Contract Lock (Sequential — Lead Agent)
 * Fork & Workspace Setup:
   * Fork/rename the Hello World repo and update root Cargo.toml to include domain, ports, adapters, ffi, desktop (and cli if porting the TUI).
 * Implement domain/:
   * GroceryItem { id: String, name: String, checked: bool, order: u32 }
   * GroceryCommand (Add, ToggleChecked, Move, Remove)
   * DomainError
 * Implement ports/:
   * GroceryStore trait (apply commands, list items, export/import CRDT delta updates, subscribe to changes)
   * P2PTransport / PeerSyncSession / SyncSessionFactory traits (host ticket generation, join via ticket, send/receive delta frames)
 * Verify: Run cargo check -p domain -p ports before fanning out.
### Phase 2: Adapters & FFI Facade (Parallel Subagents)
Delegate these three workstreams concurrently—they share no mutable files as long as they strictly honor ports/.
 * Subagent A — CRDT Adapter (adapters/src/loro.rs)
   * Scope: adapters/src/loro.rs + unit tests.
   * Tasks:
     * Implement GroceryStore using LoroMovableList (for deterministic drag-and-drop ordering) and LoroMap (for item fields).
     * Support snapshot persistence (save/load bytes to disk) and version-vector delta export/import.
     * Write unit tests for concurrent add, concurrent check-off, reorder conflicts, and offline merge.
 * Subagent B — P2P Transport Adapter (adapters/src/iroh.rs)
   * Scope: adapters/src/iroh.rs + integration test.
   * Tasks:
     * Implement P2PTransport and PeerSyncSession using iroh QUIC endpoints.
     * Implement host() returning a shareable ticket string and join(ticket) connecting to the host peer and streaming binary CRDT deltas bidirectionally.
     * Write a loopback/local integration test proving two endpoints exchange arbitrary byte frames.
 * Subagent C — UniFFI Facade (ffi/)
   * Scope: ffi/Cargo.toml, ffi/src/lib.rs, ffi/uniffi-bindgen.rs.
   * Tasks:
     * Replace greet / get_count / increment with a thread-safe GroceryApp object (initially wired against a trait object / mock store so it compiles independently of Subagents A & B).
     * Export: add_item(name), toggle_checked(id), move_item(id, to_index), list_items(), start_host() -> String, join_session(ticket).
     * Export a callback interface StoreListener { fn on_items_changed(&self, items: Vec<GroceryItemRecord>); } so reactive UIs receive live peer updates.
     * Regenerate Kotlin & Swift UniFFI bindings and verify they compile cleanly.
### Phase 3: Integration & UI Surfaces (Parallel Subagents)
After Phase 2 merges and ffi is wired to the real loro.rs + iroh.rs adapters, run these subagents in parallel:
 * Subagent D — Desktop GPUI App (desktop/)
   * Scope: desktop/src/.
   * Tasks:
     * Replace the Hello World counter UI with: text input + Add button, checkable item rows, reorder controls (up/down or drag), and a Host/Join ticket bar showing connection state.
     * Subscribe to StoreListener / store channel updates to re-render GPUI views on remote peer edits.
 * Subagent E — Mobile Shared Compose UI (mobile/shared/)
   * Scope: mobile/shared/src/commonMain/kotlin/.
   * Tasks:
     * Build a GroceryViewModel holding a StateFlow<List<GroceryItemRecord>> wired to the generated UniFFI GroceryApp + StoreListener.
     * Replace App.kt placeholder UI with a clean Compose Multiplatform list screen (add item, toggle check, reorder, and a modal/bar for Host/Join ticket).
     * Verify Android compilation (./gradlew :android:assembleDebug).
 * Subagent F — Headless / CLI Peer (cli/) (Optional)
   * Scope: cli/.
   * Tasks:
     * Wire a minimal clap binary with host and join <ticket> commands that keeps a persistent Loro snapshot on disk and prints incoming updates—ready to run as an always-on peer on a home server later.
## 4. Verification & Acceptance Criteria
 * [ ] cargo test -p adapters passes concurrent CRDT merge tests (loro.rs) and loopback transport tests (iroh.rs).
 * [ ] ffi/ generates clean Kotlin and Swift bindings with zero manual edits and no leaked loro/iroh types.
 * [ ] cargo run -p desktop opens a GPUI window that can host/join a ticket and sync add/toggle/move mutations live with a second desktop or CLI peer.
 * [ ] mobile/android compiles and runs the shared Compose Multiplatform UI against the Rust ffi library, syncing live with the desktop GPUI peer over iroh.
 * [ ] domain/ and ports/ contain zero imports from loro, iroh, uniffi, or gpui.
 * [ ] No old Hello World symbols (greet, get_count, increment) remain in the codebase.
## 5. Follow-On Milestones (Out of Scope for This Handoff)
Once the above criteria pass:
 * Run the cli headless peer on your NixOS server (orbital) for always-on sync and future Home Assistant todo integration.
 * Wire Siri/App Intents in mobile/ios/App/ (AddGroceryItemIntent, CheckOffGroceryItemIntent) into the live shared KMP session, with App Shortcuts phrases for Siri.
 * Build the thin native SwiftUI WatchApp/ companion (WatchConnectivity or direct XCFramework).
