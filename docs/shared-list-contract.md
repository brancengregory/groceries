# Shared-list baseline contract

Goal: one persistent shared grocery list per couple, paired once with an invite
code and automatically kept in sync with an always-on anchor. Ad hoc
`Host`/`Join` tickets remain available.

## Ports (already added)

`ports::transport` adds:

```rust
pub trait PeerSyncHub: Send + Sync {
    async fn accept(&self) -> Result<Arc<dyn PeerSyncSession>, TransportError>;
    async fn close(&self) -> Result<(), TransportError>;
}
pub struct HostedHub { ticket: Ticket, hub: Arc<dyn PeerSyncHub> }
impl P2PTransport {
    async fn host_hub(&self) -> Result<HostedHub, TransportError>;
}
```

Default `host_hub` returns `TransportError::Protocol` for transports that only
support one peer. Adapter A implements it in `adapters/src/iroh.rs`.

## Invite code format

`groceries-invite-v1:` followed by compact JSON:

```json
{"list_id":"<uuid>","secret":"<uuid>","anchor_ticket":"groceries-ticket-v1:..."}
```

- Prefix malformed/empty -> `InvalidInvite`.
- `list_id` and `secret` are stable identifiers persisted by the anchor.
- `anchor_ticket` is the anchor's iroh ticket. The anchor uses a persisted iroh
  secret key (`<data_file>.identity`) so its endpoint id stays stable across
  restarts.

## FFI contract (workstream B)

`ffi/src/lib.rs` exports:

```rust
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct SharedListProfile {
    pub list_id: String,
    pub secret: String,
    pub anchor_ticket: String,
}

#[uniffi::export]
pub fn create_invite_code(profile: SharedListProfile) -> Result<String, GroceryError>;
#[uniffi::export]
pub fn parse_invite_code(code: String) -> Result<SharedListProfile, GroceryError>;
#[uniffi::export]
pub fn open_local_grocery_app(snapshot: Option<Vec<u8>>) -> Result<Arc<GroceryApp>, GroceryError>;
#[uniffi::export]
pub fn open_shared_list_grocery_app(
    invite_code: String,
    snapshot: Option<Vec<u8>>,
) -> Result<Arc<GroceryApp>, GroceryError>;

#[uniffi::export]
impl GroceryApp {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self>;

    // existing local/listener/sync methods unchanged:
    add_item, toggle_checked, move_item, remove_item, list_items,
    set_listener, clear_listener, start_host, join_session, stop_sync, is_syncing,

    // new:
    pub fn connect_shared_list(&self, invite_code: String) -> Result<(), GroceryError>;
    pub fn snapshot_bytes(&self) -> Result<Vec<u8>, GroceryError>;
    pub fn invite_code(&self) -> Option<String>;
    pub fn shared_list_profile(&self) -> Option<SharedListProfile>;
}
```

`GroceryError` gains `InvalidInvite { reason: String }` (keep `reason`, never
`message`, to avoid Kotlin `Throwable.message` collision).

Behaviour:
- `open_local_grocery_app(snapshot)` creates the real Loro store, imports
  `snapshot` if present, and does not auto-connect.
- `open_shared_list_grocery_app(invite, snapshot)` parses the invite, creates
  the imported store, remembers the profile, and starts an auto-reconnect loop
  that joins `anchor_ticket`, syncs, and retries every 2 seconds after a
  disconnect/error.
- `connect_shared_list(invite)` replaces any active sync/auto-connect loop,
  stores the profile, and starts the auto-reconnect loop immediately.
- `stop_sync`, `start_host`, and `join_session` cancel any active auto-connect
  loop; `is_syncing()` is true while a hub host, join session, or auto-connect
  loop is active.
- `start_host()` uses `host_hub()` to accept multiple concurrent peers on one
  ticket. Each accepted peer gets its own sync loop/subscription. Closing one
  peer must not stop the hub or other peers; `stop_sync()` closes all.
  If `host_hub()` is unsupported, fall back to single-peer `host()`.
- `snapshot_bytes()` exports the current full Loro snapshot for shell
  persistence.
- `invite_code()` / `shared_list_profile()` return the configured shared-list
  identity when one exists.

## Shell contracts

### Desktop D
- Data dir: `GROCERIES_DATA_DIR`, else `$XDG_DATA_HOME/groceries`, else
  `$HOME/.local/share/groceries`.
- Files: `snapshot.bin`, `invite.txt`.
- Startup: if `invite.txt` exists -> `open_shared_list_grocery_app(invite, snapshot)`;
  otherwise `open_local_grocery_app(snapshot)` (fallback to `GroceryApp::new()`).
- Save `snapshot_bytes()` to `snapshot.bin` whenever items change.
- Sync panel adds shared-list invite input + “Use shared list” action calling
  `connect_shared_list` and saving `invite.txt`; existing ad hoc Host/Stop/Join
  stays.

### Mobile E
- Platform storage expect/actual (`GroceriesStorage`) for `snapshot` bytes and
  `invite` string in `mobile/shared/src/commonMain/kotlin/ui/`.
  Android uses app files dir configured from `MainActivity`; iOS uses app
  documents directory in `iosMain`.
- `GroceryViewModel` opens shared list when invite persisted, else local list;
  saves snapshot on listener/update changes; exposes `useSharedList(invite)`
  saving invite + calling `connect_shared_list`.
- Compose SyncCard keeps ad hoc Host/Stop/Join and adds shared-list invite
  input + link action. Keep design system theme/tokens.

### CLI / Web C
- `groceries serve` is the anchor:
  - optional `--passcode <CODE>` (env `GROCERIES_PASSCODE`) enables cookie login;
  - persistent iroh identity at `<data_file>.identity`;
  - persistent `list_id`/`secret` at `<data_file>.list-id` and
    `<data_file>.secret`;
  - start multi-peer hub via `GroceryApp::start_host()`, build invite with
    `demo_ffi::create_invite_code`, write `<data_file>.invite`, print
    `Invite: <code>`;
  - add `groceries invite` subcommand to print `<data_file>.invite`;
  - expose invite in authenticated web state/UI so phones can copy it to pair
    native apps.
- Passcode auth: when set, `/` shows a token-styled login page, `POST /login`
  form field `passcode` accepts the passcode or the trimmed shared-list invite
  code and sets an HttpOnly SameSite=Lax session cookie; `/api/*`
  requires the cookie (401 JSON otherwise); static CSS/fonts remain public.
  When unset, behave as today.
- Keep `/api/events` SSE and existing design-system UI; add invite display
  with a scannable QR code rendered server-side at `/api/qr.svg?text=...`;
  the Sync panel also shows a QR code for the host ticket.

### Anchor / iroh A
- `IrohTransport::with_identity(path)` and
  `IrohTransportFactory::with_identity(path)` read or create a 32-byte secret
  key file, creating parent directories; production hosts reuse endpoint id.
- Implement `host_hub()` and `PeerSyncHub` accepting many concurrent peers on
  one ticket. Child session `close()` closes its own connection/stream only,
  never the shared hub endpoint.
- Keep existing single-peer `host()`/`join()` and loopback tests working.
