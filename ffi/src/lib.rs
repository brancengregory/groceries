//! UniFFI facade for groceries.
//!
//! Exposes the thread-safe [`GroceryApp`] controller, [`GroceryItemRecord`],
//! [`StoreListener`], and [`GroceryError`] over the ports traits. Concrete
//! adapter types stay behind the ports and never appear in the exported surface.

#[cfg(test)]
mod mock;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use domain::{DomainError, GroceryCommand, GroceryItem};
use ports::{
    ChangeListener, CrdtDelta, CrdtSnapshot, GroceryStore, P2PTransport, PeerSyncHub,
    PeerSyncSession, StoreError, SubscriptionId, SyncFrame, SyncSessionFactory, Ticket,
    TransportError, VersionVector,
};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio::sync::watch;
use uniffi::setup_scaffolding;
use uuid::Uuid;

setup_scaffolding!();

const INVITE_PREFIX: &str = "groceries-invite-v1:";
const AUTO_RECONNECT_INTERVAL: Duration = Duration::from_secs(2);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// One grocery item as seen by every shell.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct GroceryItemRecord {
    pub id: String,
    pub name: String,
    pub checked: bool,
    pub order: u32,
}

impl From<GroceryItem> for GroceryItemRecord {
    fn from(item: GroceryItem) -> Self {
        Self {
            id: item.id,
            name: item.name,
            checked: item.checked,
            order: item.order,
        }
    }
}

/// Shared-list pairing identity carried by an invite code.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct SharedListProfile {
    pub list_id: String,
    pub secret: String,
    pub anchor_ticket: String,
}

#[derive(Serialize, Deserialize)]
struct InvitePayload {
    list_id: String,
    secret: String,
    anchor_ticket: String,
}

/// Encodes a shared-list profile as a versioned invite code.
#[uniffi::export]
pub fn create_invite_code(profile: SharedListProfile) -> Result<String, GroceryError> {
    let payload = InvitePayload {
        list_id: profile.list_id,
        secret: profile.secret,
        anchor_ticket: profile.anchor_ticket,
    };
    let json = serde_json::to_string(&payload).map_err(|error| GroceryError::InvalidInvite {
        reason: format!("could not encode invite code: {error}"),
    })?;
    Ok(format!("{INVITE_PREFIX}{json}"))
}

/// Parses a versioned shared-list invite code into its profile.
#[uniffi::export]
pub fn parse_invite_code(code: String) -> Result<SharedListProfile, GroceryError> {
    let trimmed = code.trim();
    if trimmed.is_empty() {
        return Err(GroceryError::InvalidInvite {
            reason: "invite code must not be empty".to_owned(),
        });
    }
    let Some(payload) = trimmed.strip_prefix(INVITE_PREFIX) else {
        return Err(GroceryError::InvalidInvite {
            reason: format!("invite code must start with '{INVITE_PREFIX}'"),
        });
    };
    if payload.trim().is_empty() {
        return Err(GroceryError::InvalidInvite {
            reason: "invite code payload is empty".to_owned(),
        });
    }
    let payload = serde_json::from_str::<InvitePayload>(payload).map_err(|error| {
        GroceryError::InvalidInvite {
            reason: format!("could not parse invite code: {error}"),
        }
    })?;
    Ok(SharedListProfile {
        list_id: payload.list_id,
        secret: payload.secret,
        anchor_ticket: payload.anchor_ticket,
    })
}

/// Opens a local-only grocery app backed by the persistent local store.
#[uniffi::export]
pub fn open_local_grocery_app(
    snapshot: Option<Vec<u8>>,
) -> Result<Arc<GroceryApp>, GroceryError> {
    open_local_with_parts(
        snapshot,
        adapters::new_grocery_store(),
        adapters::new_transport_factory(),
    )
}

/// Opens a grocery app configured for a shared list and starts its
/// auto-reconnect loop immediately.
#[uniffi::export]
pub fn open_shared_list_grocery_app(
    invite_code: String,
    snapshot: Option<Vec<u8>>,
) -> Result<Arc<GroceryApp>, GroceryError> {
    open_shared_list_with_parts(
        invite_code,
        snapshot,
        adapters::new_grocery_store(),
        adapters::new_transport_factory(),
    )
}

/// Callback interface notified whenever the list changes.
#[uniffi::export(with_foreign)]
pub trait StoreListener: Send + Sync {
    fn on_items_changed(&self, items: Vec<GroceryItemRecord>);
}

/// User-readable errors surfaced across the FFI boundary.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum GroceryError {
    Domain { reason: String },
    Store { reason: String },
    Transport { reason: String },
    InvalidTicket { reason: String },
    InvalidInvite { reason: String },
}

impl GroceryError {
    fn from_domain(error: DomainError) -> Self {
        Self::Domain {
            reason: error.to_string(),
        }
    }

    fn from_store(error: StoreError) -> Self {
        match error {
            StoreError::Domain(domain_error) => Self::from_domain(domain_error),
            other => Self::Store {
                reason: other.to_string(),
            },
        }
    }

    fn from_transport(error: TransportError) -> Self {
        match error {
            TransportError::InvalidTicket(message) => Self::InvalidTicket {
                reason: format!("invalid ticket: {message}"),
            },
            other => Self::Transport {
                reason: other.to_string(),
            },
        }
    }
}

impl fmt::Display for GroceryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Domain { reason }
            | Self::Store { reason }
            | Self::Transport { reason }
            | Self::InvalidTicket { reason }
            | Self::InvalidInvite { reason } => formatter.write_str(reason),
        }
    }
}

impl std::error::Error for GroceryError {}

struct ActiveSession {
    generation: u64,
    session: Arc<dyn PeerSyncSession>,
    cancel: watch::Sender<bool>,
}

struct ActiveHub {
    generation: u64,
    hub: Arc<dyn PeerSyncHub>,
    cancel: watch::Sender<bool>,
    accept_task: tokio::task::JoinHandle<()>,
    children: Arc<Mutex<HashMap<u64, Arc<dyn PeerSyncSession>>>>,
}

struct ActiveAutoConnect {
    generation: u64,
    cancel: watch::Sender<bool>,
}

enum ActiveMode {
    Session(ActiveSession),
    Hub(ActiveHub),
    AutoConnect(ActiveAutoConnect),
}

struct Inner {
    store: Arc<dyn GroceryStore>,
    factory: Arc<dyn SyncSessionFactory>,
    transport: Mutex<Option<Arc<dyn P2PTransport>>>,
    listener: Mutex<Option<Arc<dyn StoreListener>>>,
    ui_subscription: Mutex<Option<SubscriptionId>>,
    wiring_error: Mutex<Option<GroceryError>>,
    active: Mutex<Option<ActiveMode>>,
    profile: Mutex<Option<SharedListProfile>>,
    next_generation: AtomicU64,
}

impl Inner {
    fn records(&self) -> Result<Vec<GroceryItemRecord>, GroceryError> {
        self.store
            .list_items()
            .map_err(GroceryError::from_store)
            .map(|items| items.into_iter().map(GroceryItemRecord::from).collect())
    }

    fn notify_ui_listener(&self) {
        let listener = { lock(&self.listener).clone() };
        let Some(listener) = listener else {
            return;
        };
        if let Ok(items) = self.records() {
            listener.on_items_changed(items);
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(subscription) = lock(&self.ui_subscription).take() {
            let _ = self.store.unsubscribe(subscription);
        }
    }
}

/// Thread-safe controller shared by every front-end shell.
#[derive(uniffi::Object)]
pub struct GroceryApp {
    inner: Arc<Inner>,
    runtime: tokio::runtime::Runtime,
}

impl GroceryApp {
    /// Rust-only constructor for injecting a custom store and transport factory.
    ///
    /// Not exported through UniFFI; used by tests, desktop, and CLI.
    pub fn with_parts(
        store: Arc<dyn GroceryStore>,
        factory: Arc<dyn SyncSessionFactory>,
    ) -> Arc<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("failed to build Tokio runtime for GroceryApp");

        let inner = Arc::new(Inner {
            store,
            factory,
            transport: Mutex::new(None),
            listener: Mutex::new(None),
            ui_subscription: Mutex::new(None),
            wiring_error: Mutex::new(None),
            active: Mutex::new(None),
            profile: Mutex::new(None),
            next_generation: AtomicU64::new(1),
        });

        let weak = Arc::downgrade(&inner);
        let listener: ChangeListener = Arc::new(move || {
            if let Some(inner) = weak.upgrade() {
                inner.notify_ui_listener();
            }
        });
        match inner.store.subscribe(listener) {
            Ok(subscription) => *lock(&inner.ui_subscription) = Some(subscription),
            Err(error) => *lock(&inner.wiring_error) = Some(GroceryError::from_store(error)),
        }

        Arc::new(Self { inner, runtime })
    }

    fn transport(&self) -> Arc<dyn P2PTransport> {
        transport_for_inner(&self.inner)
    }

    fn cancel_active(&self) {
        let previous = { lock(&self.inner.active).take() };
        if let Some(previous) = previous {
            cancel_mode(previous, &self.runtime);
        }
    }

    fn install_active(&self, mode: ActiveMode) {
        let previous = { lock(&self.inner.active).replace(mode) };
        if let Some(previous) = previous {
            cancel_mode(previous, &self.runtime);
        }
    }

    fn start_session(&self, session: Arc<dyn PeerSyncSession>) -> Result<(), GroceryError> {
        let (change_tx, change_rx) = mpsc::unbounded_channel();
        let subscription = match self.inner.store.subscribe(Arc::new(move || {
            let _ = change_tx.send(());
        })) {
            Ok(subscription) => subscription,
            Err(error) => {
                let session_for_close = Arc::clone(&session);
                self.runtime.spawn(async move {
                    let _ = session_for_close.close().await;
                });
                return Err(GroceryError::from_store(error));
            }
        };

        let generation = self.inner.next_generation.fetch_add(1, Ordering::SeqCst);
        let (cancel_tx, cancel_rx) = watch::channel(false);
        self.install_active(ActiveMode::Session(ActiveSession {
            generation,
            session: Arc::clone(&session),
            cancel: cancel_tx,
        }));

        let inner = Arc::clone(&self.inner);
        self.runtime.spawn(run_sync(
            inner,
            session,
            subscription,
            change_rx,
            cancel_rx,
            SyncOwner::Single { generation },
        ));
        Ok(())
    }

    fn start_hub(&self, hub: Arc<dyn PeerSyncHub>) {
        let generation = self.inner.next_generation.fetch_add(1, Ordering::SeqCst);
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let children = Arc::new(Mutex::new(HashMap::new()));
        let inner = Arc::clone(&self.inner);
        let hub_for_task = Arc::clone(&hub);
        let children_for_task = Arc::clone(&children);
        let accept_task = self.runtime.spawn(run_hub_accept(
            inner,
            generation,
            hub_for_task,
            cancel_rx,
            children_for_task,
        ));
        self.install_active(ActiveMode::Hub(ActiveHub {
            generation,
            hub,
            cancel: cancel_tx,
            accept_task,
            children,
        }));
    }

    fn connect_shared_list_profile(&self, profile: SharedListProfile) -> Result<(), GroceryError> {
        let ticket =
            Ticket::parse(profile.anchor_ticket.clone()).map_err(GroceryError::from_transport)?;
        self.cancel_active();
        *lock(&self.inner.profile) = Some(profile);
        let generation = self.inner.next_generation.fetch_add(1, Ordering::SeqCst);
        let (cancel_tx, cancel_rx) = watch::channel(false);
        self.install_active(ActiveMode::AutoConnect(ActiveAutoConnect {
            generation,
            cancel: cancel_tx,
        }));
        let inner = Arc::clone(&self.inner);
        self.runtime
            .spawn(run_auto_connect(inner, ticket, cancel_rx, generation));
        Ok(())
    }
}

/// Rust-only helpers shared with tests so mock stores and transports can
/// exercise the same open path as the exported functions.
pub(crate) fn open_local_with_parts(
    snapshot: Option<Vec<u8>>,
    store: Arc<dyn GroceryStore>,
    factory: Arc<dyn SyncSessionFactory>,
) -> Result<Arc<GroceryApp>, GroceryError> {
    if let Some(bytes) = snapshot {
        store
            .import_snapshot(&CrdtSnapshot::new(bytes))
            .map_err(GroceryError::from_store)?;
    }
    Ok(GroceryApp::with_parts(store, factory))
}

pub(crate) fn open_shared_list_with_parts(
    invite_code: String,
    snapshot: Option<Vec<u8>>,
    store: Arc<dyn GroceryStore>,
    factory: Arc<dyn SyncSessionFactory>,
) -> Result<Arc<GroceryApp>, GroceryError> {
    let profile = parse_invite_code(invite_code)?;
    let app = open_local_with_parts(snapshot, store, factory)?;
    app.connect_shared_list_profile(profile)?;
    Ok(app)
}

#[uniffi::export]
impl GroceryApp {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        let (store, factory) = default_parts();
        Self::with_parts(store, factory)
    }

    pub fn add_item(&self, name: String) -> Result<(), GroceryError> {
        let id = Uuid::new_v4().to_string();
        self.inner
            .store
            .apply(GroceryCommand::Add { id, name })
            .map_err(GroceryError::from_store)
    }

    pub fn toggle_checked(&self, id: String) -> Result<(), GroceryError> {
        self.inner
            .store
            .apply(GroceryCommand::ToggleChecked { id })
            .map_err(GroceryError::from_store)
    }

    pub fn move_item(&self, id: String, to_index: u32) -> Result<(), GroceryError> {
        self.inner
            .store
            .apply(GroceryCommand::Move { id, to_index })
            .map_err(GroceryError::from_store)
    }

    pub fn remove_item(&self, id: String) -> Result<(), GroceryError> {
        self.inner
            .store
            .apply(GroceryCommand::Remove { id })
            .map_err(GroceryError::from_store)
    }

    pub fn list_items(&self) -> Result<Vec<GroceryItemRecord>, GroceryError> {
        self.inner.records()
    }

    pub fn set_listener(&self, listener: Arc<dyn StoreListener>) -> Result<(), GroceryError> {
        if let Some(error) = lock(&self.inner.wiring_error).clone() {
            return Err(error);
        }
        *lock(&self.inner.listener) = Some(listener);
        let items = self.inner.records()?;
        let current = { lock(&self.inner.listener).clone() };
        if let Some(listener) = current {
            listener.on_items_changed(items);
        }
        Ok(())
    }

    pub fn clear_listener(&self) {
        *lock(&self.inner.listener) = None;
    }

    pub fn start_host(&self) -> Result<String, GroceryError> {
        self.cancel_active();
        let transport = self.transport();
        match self.runtime.block_on(async { transport.host_hub().await }) {
            Ok(hosted) => {
                let (ticket, hub) = hosted.into_parts();
                self.start_hub(hub);
                Ok(ticket.to_string())
            }
            Err(TransportError::Protocol(_)) => {
                let hosted = self
                    .runtime
                    .block_on(async { transport.host().await })
                    .map_err(GroceryError::from_transport)?;
                let (ticket, session) = hosted.into_parts();
                self.start_session(session)?;
                Ok(ticket.to_string())
            }
            Err(error) => Err(GroceryError::from_transport(error)),
        }
    }

    pub fn join_session(&self, ticket: String) -> Result<(), GroceryError> {
        let ticket = Ticket::parse(ticket).map_err(GroceryError::from_transport)?;
        self.cancel_active();
        let transport = self.transport();
        let session = self
            .runtime
            .block_on(async { transport.join(&ticket).await })
            .map_err(GroceryError::from_transport)?;
        self.start_session(session)
    }

    pub fn stop_sync(&self) -> Result<(), GroceryError> {
        self.cancel_active();
        Ok(())
    }

    pub fn is_syncing(&self) -> bool {
        lock(&self.inner.active).is_some()
    }

    pub fn connect_shared_list(&self, invite_code: String) -> Result<(), GroceryError> {
        let profile = parse_invite_code(invite_code)?;
        self.connect_shared_list_profile(profile)
    }

    pub fn snapshot_bytes(&self) -> Result<Vec<u8>, GroceryError> {
        self.inner
            .store
            .export_snapshot()
            .map(|snapshot| snapshot.into_bytes())
            .map_err(GroceryError::from_store)
    }

    pub fn invite_code(&self) -> Option<String> {
        self.shared_list_profile()
            .and_then(|profile| create_invite_code(profile).ok())
    }

    pub fn shared_list_profile(&self) -> Option<SharedListProfile> {
        lock(&self.inner.profile).clone()
    }
}

fn default_parts() -> (Arc<dyn GroceryStore>, Arc<dyn SyncSessionFactory>) {
    (
        adapters::new_grocery_store(),
        adapters::new_transport_factory(),
    )
}

fn transport_for_inner(inner: &Arc<Inner>) -> Arc<dyn P2PTransport> {
    let mut guard = lock(&inner.transport);
    if let Some(transport) = guard.as_ref() {
        return Arc::clone(transport);
    }
    let transport = inner.factory.create_transport();
    *guard = Some(Arc::clone(&transport));
    transport
}

fn cancel_mode(mode: ActiveMode, runtime: &tokio::runtime::Runtime) {
    match mode {
        ActiveMode::Session(active) => {
            let _ = active.cancel.send(true);
            let session = active.session;
            runtime.spawn(async move {
                let _ = session.close().await;
            });
        }
        ActiveMode::Hub(active) => {
            let _ = active.cancel.send(true);
            active.accept_task.abort();
            let children: Vec<Arc<dyn PeerSyncSession>> = {
                let mut guard = lock(&active.children);
                guard.drain().map(|(_, session)| session).collect()
            };
            let hub = active.hub;
            runtime.spawn(async move {
                let _ = hub.close().await;
                for child in children {
                    let _ = child.close().await;
                }
            });
        }
        ActiveMode::AutoConnect(active) => {
            let _ = active.cancel.send(true);
        }
    }
}

async fn wait_cancel(receiver: &mut watch::Receiver<bool>) {
    if *receiver.borrow() {
        return;
    }
    let _ = receiver.changed().await;
}

async fn send_frame_cancellable(
    session: &Arc<dyn PeerSyncSession>,
    frame: SyncFrame,
    cancel: &mut watch::Receiver<bool>,
) -> Result<(), ()> {
    let send = session.send_frame(frame);
    tokio::pin!(send);
    tokio::select! {
        () = wait_cancel(cancel) => Err(()),
        result = &mut send => result.map_err(|_| ()),
    }
}

enum SyncOwner {
    Single {
        generation: u64,
    },
    Child {
        id: u64,
        children: Arc<Mutex<HashMap<u64, Arc<dyn PeerSyncSession>>>>,
    },
    Auto,
}

fn spawn_child_session(
    inner: &Arc<Inner>,
    session: Arc<dyn PeerSyncSession>,
    cancel: watch::Receiver<bool>,
    children: &Arc<Mutex<HashMap<u64, Arc<dyn PeerSyncSession>>>>,
) {
    let (change_tx, change_rx) = mpsc::unbounded_channel();
    let subscription = match inner.store.subscribe(Arc::new(move || {
        let _ = change_tx.send(());
    })) {
        Ok(subscription) => subscription,
        Err(_) => {
            let session_for_close = Arc::clone(&session);
            tokio::spawn(async move {
                let _ = session_for_close.close().await;
            });
            return;
        }
    };

    let id = inner.next_generation.fetch_add(1, Ordering::SeqCst);
    lock(children).insert(id, Arc::clone(&session));
    let inner_owned = Arc::clone(inner);
    let children_owned = Arc::clone(children);
    tokio::spawn(run_sync(
        inner_owned,
        session,
        subscription,
        change_rx,
        cancel,
        SyncOwner::Child {
            id,
            children: children_owned,
        },
    ));
}

async fn run_hub_accept(
    inner: Arc<Inner>,
    generation: u64,
    hub: Arc<dyn PeerSyncHub>,
    mut cancel: watch::Receiver<bool>,
    children: Arc<Mutex<HashMap<u64, Arc<dyn PeerSyncSession>>>>,
) {
    loop {
        if *cancel.borrow() {
            break;
        }
        let accept = hub.accept();
        tokio::pin!(accept);
        let accepted = tokio::select! {
            () = wait_cancel(&mut cancel) => break,
            result = &mut accept => result,
        };
        match accepted {
            Ok(session) => {
                if *cancel.borrow() {
                    let _ = session.close().await;
                    break;
                }
                spawn_child_session(&inner, session, cancel.clone(), &children);
            }
            Err(_) => break,
        }
    }

    let _ = hub.close().await;
    let remaining: Vec<Arc<dyn PeerSyncSession>> = {
        let mut guard = lock(&children);
        guard.drain().map(|(_, session)| session).collect()
    };
    for session in remaining {
        let _ = session.close().await;
    }

    let mut active = lock(&inner.active);
    let matches = matches!(
        active.as_ref(),
        Some(ActiveMode::Hub(active)) if active.generation == generation
    );
    if matches {
        *active = None;
    }
}

async fn run_auto_connect(
    inner: Arc<Inner>,
    ticket: Ticket,
    mut cancel: watch::Receiver<bool>,
    generation: u64,
) {
    loop {
        if *cancel.borrow() {
            break;
        }
        let transport = transport_for_inner(&inner);
        let join = transport.join(&ticket);
        tokio::pin!(join);
        let joined = tokio::select! {
            () = wait_cancel(&mut cancel) => break,
            result = &mut join => result,
        };

        match joined {
            Ok(session) => {
                let (change_tx, change_rx) = mpsc::unbounded_channel();
                match inner.store.subscribe(Arc::new(move || {
                    let _ = change_tx.send(());
                })) {
                    Ok(subscription) => {
                        run_sync(
                            Arc::clone(&inner),
                            session,
                            subscription,
                            change_rx,
                            cancel.clone(),
                            SyncOwner::Auto,
                        )
                        .await;
                    }
                    Err(_) => {
                        let _ = session.close().await;
                    }
                }
            }
            Err(_) => {}
        }

        if *cancel.borrow() {
            break;
        }
        let retry = tokio::time::sleep(AUTO_RECONNECT_INTERVAL);
        tokio::select! {
            () = wait_cancel(&mut cancel) => break,
            () = retry => {}
        }
    }

    let mut active = lock(&inner.active);
    let matches = matches!(
        active.as_ref(),
        Some(ActiveMode::AutoConnect(active)) if active.generation == generation
    );
    if matches {
        *active = None;
    }
}

async fn run_sync(
    inner: Arc<Inner>,
    session: Arc<dyn PeerSyncSession>,
    subscription: SubscriptionId,
    mut changes: mpsc::UnboundedReceiver<()>,
    mut cancel: watch::Receiver<bool>,
    owner: SyncOwner,
) {
    let initial_batch = match inner.store.export_delta(None) {
        Ok(batch) => batch,
        Err(_) => {
            finish_sync(&inner, &session, subscription, owner).await;
            return;
        }
    };
    let frame = SyncFrame::new(initial_batch.delta.into_bytes());
    if send_frame_cancellable(&session, frame, &mut cancel)
        .await
        .is_err()
    {
        finish_sync(&inner, &session, subscription, owner).await;
        return;
    }
    let mut last_sent_version: Option<VersionVector> = Some(initial_batch.version);

    let mut recv_future = Box::pin(session.recv_frame());
    loop {
        let mut reset_recv = false;
        let mut should_stop = false;
        tokio::select! {
            () = wait_cancel(&mut cancel) => {
                should_stop = true;
            }
            maybe_change = changes.recv() => {
                match maybe_change {
                    Some(()) => {
                        while changes.try_recv().is_ok() {}
                        match inner.store.export_delta(last_sent_version.as_ref()) {
                            Ok(batch) => {
                                let frame = SyncFrame::new(batch.delta.into_bytes());
                                if send_frame_cancellable(&session, frame, &mut cancel).await.is_err() {
                                    should_stop = true;
                                } else {
                                    last_sent_version = Some(batch.version);
                                }
                            }
                            Err(_) => {
                                should_stop = true;
                            }
                        }
                    }
                    None => {
                        should_stop = true;
                    }
                }
            }
            result = &mut recv_future => {
                match result {
                    Ok(Some(frame)) => {
                        let delta = CrdtDelta::new(frame.into_bytes());
                        match inner.store.import_delta(&delta) {
                            Ok(_) => reset_recv = true,
                            Err(_) => should_stop = true,
                        }
                    }
                    Ok(None) | Err(_) => should_stop = true,
                }
            }
        }
        if should_stop {
            break;
        }
        if reset_recv {
            recv_future = Box::pin(session.recv_frame());
        }
    }

    finish_sync(&inner, &session, subscription, owner).await;
}

async fn finish_sync(
    inner: &Arc<Inner>,
    session: &Arc<dyn PeerSyncSession>,
    subscription: SubscriptionId,
    owner: SyncOwner,
) {
    let _ = inner.store.unsubscribe(subscription);
    let _ = session.close().await;
    match owner {
        SyncOwner::Single { generation } => {
            let mut active = lock(&inner.active);
            let matches = matches!(
                active.as_ref(),
                Some(ActiveMode::Session(active)) if active.generation == generation
            );
            if matches {
                *active = None;
            }
        }
        SyncOwner::Child { id, children } => {
            let _ = lock(&children).remove(&id);
        }
        SyncOwner::Auto => {}
    }
}
