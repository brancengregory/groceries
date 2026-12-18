//! In-memory stand-ins for the store and transport ports.
//!
//! These keep the UniFFI facade testable without real network or CRDT
//! dependencies. They are never exported through UniFFI.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;
use domain::{DomainError, GroceryCommand, GroceryItem};
use ports::{
    ChangeListener, CrdtDelta, CrdtSnapshot, DeltaBatch, GroceryStore, HostedHub, HostedSession,
    P2PTransport, PeerSyncHub, PeerSyncSession, StoreError, SubscriptionId, SyncFrame,
    SyncSessionFactory, Ticket, TransportError, VersionVector,
};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
enum WireOpKind {
    Add { item_id: String, name: String },
    Toggle { item_id: String },
    Move { item_id: String, to_index: u32 },
    Remove { item_id: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WireOp {
    origin: String,
    seq: u64,
    clock: u64,
    kind: WireOpKind,
}

impl WireOp {
    fn id(&self) -> String {
        format!("{}:{}", self.origin, self.seq)
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct WireLog {
    ops: Vec<WireOp>,
}

struct ReplicaState {
    items: Vec<GroceryItem>,
    ops: Vec<WireOp>,
    seen_ops: HashMap<String, ()>,
    origin: String,
    next_seq: u64,
    max_clock: u64,
    revision: u64,
}

impl ReplicaState {
    fn new() -> Self {
        Self {
            items: Vec::new(),
            ops: Vec::new(),
            seen_ops: HashMap::new(),
            origin: uuid::Uuid::new_v4().to_string(),
            next_seq: 1,
            max_clock: 0,
            revision: 0,
        }
    }

    fn sorted_ops(&self) -> Vec<WireOp> {
        let mut ops = self.ops.clone();
        ops.sort_by(|left, right| {
            (left.clock, &left.origin, left.seq).cmp(&(right.clock, &right.origin, right.seq))
        });
        ops
    }

    fn replay(ops: &[WireOp]) -> Vec<GroceryItem> {
        let mut items: Vec<GroceryItem> = Vec::new();
        for op in ops {
            match &op.kind {
                WireOpKind::Add { item_id, name } => {
                    if !items.iter().any(|item| item.id == *item_id) {
                        items.push(GroceryItem {
                            id: item_id.clone(),
                            name: name.clone(),
                            checked: false,
                            order: items.len() as u32,
                        });
                    }
                }
                WireOpKind::Toggle { item_id } => {
                    if let Some(item) = items.iter_mut().find(|item| item.id == *item_id) {
                        item.checked = !item.checked;
                    }
                }
                WireOpKind::Move { item_id, to_index } => {
                    if let Some(position) = items.iter().position(|item| item.id == *item_id) {
                        let item = items.remove(position);
                        let target = usize::try_from(*to_index)
                            .unwrap_or(usize::MAX)
                            .min(items.len());
                        items.insert(target, item);
                    }
                }
                WireOpKind::Remove { item_id } => {
                    if let Some(position) = items.iter().position(|item| item.id == *item_id) {
                        items.remove(position);
                    }
                }
            }
            for (index, item) in items.iter_mut().enumerate() {
                item.order = index as u32;
            }
        }
        items
    }

    fn append_op(&mut self, kind: WireOpKind) {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.max_clock += 1;
        let op = WireOp {
            origin: self.origin.clone(),
            seq,
            clock: self.max_clock,
            kind,
        };
        self.seen_ops.insert(op.id(), ());
        self.ops.push(op);
        let sorted = self.sorted_ops();
        self.items = Self::replay(&sorted);
    }

    fn merge_ops(&mut self, incoming: Vec<WireOp>) -> bool {
        let mut added = false;
        for op in incoming {
            let op_id = op.id();
            if self.seen_ops.contains_key(&op_id) {
                continue;
            }
            self.max_clock = self.max_clock.max(op.clock);
            self.seen_ops.insert(op_id, ());
            self.ops.push(op);
            added = true;
        }
        if !added {
            return false;
        }
        let sorted = self.sorted_ops();
        let new_items = Self::replay(&sorted);
        let changed = new_items != self.items;
        self.items = new_items;
        self.revision += 1;
        changed
    }
}

/// Minimal operation-log CRDT mock used by [`crate::GroceryApp::new`] and tests.
pub(crate) struct MemoryStore {
    state: Mutex<ReplicaState>,
    listeners: Mutex<HashMap<SubscriptionId, ChangeListener>>,
    next_subscription: AtomicU64,
}

impl MemoryStore {
    pub(crate) fn new() -> Self {
        Self {
            state: Mutex::new(ReplicaState::new()),
            listeners: Mutex::new(HashMap::new()),
            next_subscription: AtomicU64::new(1),
        }
    }

    fn notify(&self) {
        let listeners: Vec<ChangeListener> = {
            let guard = lock(&self.listeners);
            guard.values().cloned().collect()
        };
        for listener in listeners {
            listener();
        }
    }

    fn encode(state: &ReplicaState) -> Result<Vec<u8>, StoreError> {
        let log = WireLog {
            ops: state.sorted_ops(),
        };
        serde_json::to_vec(&log).map_err(|error| StoreError::Encoding(error.to_string()))
    }

    fn decode(bytes: &[u8]) -> Result<Vec<WireOp>, StoreError> {
        serde_json::from_slice::<WireLog>(bytes)
            .map(|log| log.ops)
            .map_err(|error| StoreError::Decoding(error.to_string()))
    }

    fn version(state: &ReplicaState) -> VersionVector {
        VersionVector::new(state.revision.to_be_bytes().to_vec())
    }
}

impl GroceryStore for MemoryStore {
    fn apply(&self, command: GroceryCommand) -> Result<(), StoreError> {
        let kind = {
            let mut state = lock(&self.state);
            let kind = match command {
                GroceryCommand::Add { id, name } => {
                    if state.items.iter().any(|item| item.id == id) {
                        return Err(StoreError::Domain(DomainError::DuplicateItem(id)));
                    }
                    let item = GroceryItem::new(id, name, state.items.len() as u32)?;
                    WireOpKind::Add {
                        item_id: item.id,
                        name: item.name,
                    }
                }
                GroceryCommand::ToggleChecked { id } => {
                    if !state.items.iter().any(|item| item.id == id) {
                        return Err(StoreError::Domain(DomainError::ItemNotFound(id)));
                    }
                    WireOpKind::Toggle { item_id: id }
                }
                GroceryCommand::Move { id, to_index } => {
                    let len = state.items.len() as u32;
                    if to_index >= len {
                        return Err(StoreError::Domain(DomainError::MoveOutOfBounds {
                            index: to_index,
                            len,
                        }));
                    }
                    if !state.items.iter().any(|item| item.id == id) {
                        return Err(StoreError::Domain(DomainError::ItemNotFound(id)));
                    }
                    WireOpKind::Move {
                        item_id: id,
                        to_index,
                    }
                }
                GroceryCommand::Remove { id } => {
                    if !state.items.iter().any(|item| item.id == id) {
                        return Err(StoreError::Domain(DomainError::ItemNotFound(id)));
                    }
                    WireOpKind::Remove { item_id: id }
                }
            };
            state.append_op(kind);
            state.revision += 1;
            true
        };
        if kind {
            self.notify();
        }
        Ok(())
    }

    fn list_items(&self) -> Result<Vec<GroceryItem>, StoreError> {
        Ok(lock(&self.state).items.clone())
    }

    fn export_snapshot(&self) -> Result<CrdtSnapshot, StoreError> {
        let state = lock(&self.state);
        Self::encode(&state).map(CrdtSnapshot::new)
    }

    fn import_snapshot(&self, snapshot: &CrdtSnapshot) -> Result<(), StoreError> {
        let ops = Self::decode(snapshot.as_bytes())?;
        let changed = lock(&self.state).merge_ops(ops);
        if changed {
            self.notify();
        }
        Ok(())
    }

    fn export_delta(&self, _since: Option<&VersionVector>) -> Result<DeltaBatch, StoreError> {
        let state = lock(&self.state);
        let delta = CrdtDelta::new(Self::encode(&state)?);
        Ok(DeltaBatch {
            delta,
            version: Self::version(&state),
        })
    }

    fn import_delta(&self, delta: &CrdtDelta) -> Result<VersionVector, StoreError> {
        let ops = Self::decode(delta.as_bytes())?;
        let (changed, version) = {
            let mut state = lock(&self.state);
            let changed = state.merge_ops(ops);
            (changed, Self::version(&state))
        };
        if changed {
            self.notify();
        }
        Ok(version)
    }

    fn subscribe(&self, listener: ChangeListener) -> Result<SubscriptionId, StoreError> {
        let id = self.next_subscription.fetch_add(1, Ordering::SeqCst);
        lock(&self.listeners).insert(id, listener);
        Ok(id)
    }

    fn unsubscribe(&self, subscription: SubscriptionId) -> Result<(), StoreError> {
        let removed = lock(&self.listeners).remove(&subscription);
        if removed.is_some() {
            Ok(())
        } else {
            Err(StoreError::UnknownSubscription(subscription))
        }
    }
}

enum Wire {
    Frame(Vec<u8>),
    Closed,
}

struct MemorySession {
    outgoing: UnboundedSender<Wire>,
    incoming: tokio::sync::Mutex<UnboundedReceiver<Wire>>,
    closed: AtomicBool,
    closed_notify: Notify,
}

impl MemorySession {
    fn new(outgoing: UnboundedSender<Wire>, incoming: UnboundedReceiver<Wire>) -> Self {
        Self {
            outgoing,
            incoming: tokio::sync::Mutex::new(incoming),
            closed: AtomicBool::new(false),
            closed_notify: Notify::new(),
        }
    }
}

#[async_trait]
impl PeerSyncSession for MemorySession {
    async fn send_frame(&self, frame: SyncFrame) -> Result<(), TransportError> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(TransportError::Closed);
        }
        self.outgoing
            .send(Wire::Frame(frame.into_bytes()))
            .map_err(|_| TransportError::Send("loopback peer is no longer reachable".to_owned()))
    }

    async fn recv_frame(&self) -> Result<Option<SyncFrame>, TransportError> {
        if self.closed.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let mut incoming = self.incoming.lock().await;
        let message = tokio::select! {
            _ = self.closed_notify.notified() => return Ok(None),
            message = incoming.recv() => message,
        };
        match message {
            Some(Wire::Frame(bytes)) => Ok(Some(SyncFrame::new(bytes))),
            Some(Wire::Closed) | None => Ok(None),
        }
    }

    async fn close(&self) -> Result<(), TransportError> {
        if !self.closed.swap(true, Ordering::SeqCst) {
            let _ = self.outgoing.send(Wire::Closed);
            self.closed_notify.notify_one();
        }
        Ok(())
    }
}

struct PendingHost {
    guest_outgoing: UnboundedSender<Wire>,
    guest_incoming: UnboundedReceiver<Wire>,
}

struct LoopbackHubEntry {
    accepted: UnboundedSender<Arc<dyn PeerSyncSession>>,
    closed: Arc<AtomicBool>,
}

struct LoopbackHub {
    network: Arc<LoopbackNetwork>,
    ticket: String,
    accepted: tokio::sync::Mutex<UnboundedReceiver<Arc<dyn PeerSyncSession>>>,
    closed: Arc<AtomicBool>,
    closed_notify: Notify,
}

#[async_trait]
impl PeerSyncHub for LoopbackHub {
    async fn accept(&self) -> Result<Arc<dyn PeerSyncSession>, TransportError> {
        loop {
            if self.closed.load(Ordering::SeqCst) {
                return Err(TransportError::Closed);
            }
            let notified = self.closed_notify.notified();
            tokio::pin!(notified);
            let mut accepted = self.accepted.lock().await;
            if self.closed.load(Ordering::SeqCst) {
                return Err(TransportError::Closed);
            }
            tokio::select! {
                () = &mut notified => return Err(TransportError::Closed),
                maybe = accepted.recv() => match maybe {
                    Some(session) => return Ok(session),
                    None => return Err(TransportError::Closed),
                },
            }
        }
    }

    async fn close(&self) -> Result<(), TransportError> {
        if !self.closed.swap(true, Ordering::SeqCst) {
            lock(&self.network.hubs).remove(&self.ticket);
            self.closed_notify.notify_one();
        }
        Ok(())
    }
}

/// Shared registry connecting in-memory loopback hosts and peers.
pub(crate) struct LoopbackNetwork {
    next_id: AtomicU64,
    pending: Mutex<HashMap<String, PendingHost>>,
    hubs: Mutex<HashMap<String, LoopbackHubEntry>>,
}

impl LoopbackNetwork {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            next_id: AtomicU64::new(1),
            pending: Mutex::new(HashMap::new()),
            hubs: Mutex::new(HashMap::new()),
        })
    }
}

struct LoopbackTransport {
    network: Arc<LoopbackNetwork>,
}

impl LoopbackTransport {
    fn bind_hub(&self) -> Result<HostedHub, TransportError> {
        let id = self.network.next_id.fetch_add(1, Ordering::SeqCst);
        let ticket_text = format!("loopback-{id}");
        let ticket = Ticket::parse(ticket_text.clone())?;
        let (accepted_tx, accepted_rx) = mpsc::unbounded_channel();
        let closed = Arc::new(AtomicBool::new(false));
        let hub = Arc::new(LoopbackHub {
            network: Arc::clone(&self.network),
            ticket: ticket_text.clone(),
            accepted: tokio::sync::Mutex::new(accepted_rx),
            closed: Arc::clone(&closed),
            closed_notify: Notify::new(),
        });
        lock(&self.network.hubs).insert(
            ticket_text,
            LoopbackHubEntry {
                accepted: accepted_tx,
                closed,
            },
        );
        Ok(HostedHub::new(ticket, hub))
    }

    fn connect_hub(
        &self,
        ticket: &Ticket,
    ) -> Option<Result<Arc<dyn PeerSyncSession>, TransportError>> {
        let entry = {
            let hubs = lock(&self.network.hubs);
            hubs.get(ticket.as_str())
                .map(|entry| (entry.accepted.clone(), Arc::clone(&entry.closed)))
        }?;
        let (accepted, closed) = entry;
        if closed.load(Ordering::SeqCst) {
            return Some(Err(TransportError::Connect(
                "loopback hub is closed".to_owned(),
            )));
        }
        let (host_tx, guest_rx) = mpsc::unbounded_channel();
        let (guest_tx, host_rx) = mpsc::unbounded_channel();
        let host_session: Arc<dyn PeerSyncSession> = Arc::new(MemorySession::new(host_tx, host_rx));
        let guest_session: Arc<dyn PeerSyncSession> =
            Arc::new(MemorySession::new(guest_tx, guest_rx));
        Some(
            accepted
                .send(host_session)
                .map(|()| guest_session)
                .map_err(|_| {
                    TransportError::Connect("loopback hub is not accepting peers".to_owned())
                }),
        )
    }
}

#[async_trait]
impl P2PTransport for LoopbackTransport {
    async fn host(&self) -> Result<HostedSession, TransportError> {
        let id = self.network.next_id.fetch_add(1, Ordering::SeqCst);
        let ticket_text = format!("loopback-{id}");
        let ticket = Ticket::parse(ticket_text.clone())?;
        let (host_tx, guest_rx) = mpsc::unbounded_channel();
        let (guest_tx, host_rx) = mpsc::unbounded_channel();
        let host_session = Arc::new(MemorySession::new(host_tx, host_rx));
        lock(&self.network.pending).insert(
            ticket_text,
            PendingHost {
                guest_outgoing: guest_tx,
                guest_incoming: guest_rx,
            },
        );
        Ok(HostedSession::new(ticket, host_session))
    }

    async fn host_hub(&self) -> Result<HostedHub, TransportError> {
        self.bind_hub()
    }

    async fn join(&self, ticket: &Ticket) -> Result<Arc<dyn PeerSyncSession>, TransportError> {
        if let Some(connected) = self.connect_hub(ticket) {
            return connected;
        }
        let pending = lock(&self.network.pending).remove(ticket.as_str());
        let Some(pending) = pending else {
            return Err(TransportError::Connect(format!(
                "no loopback host is listening for ticket '{}'",
                ticket.as_str()
            )));
        };
        let session = MemorySession::new(pending.guest_outgoing, pending.guest_incoming);
        Ok(Arc::new(session))
    }
}

/// Transport wrapper that only supports the legacy single-peer `host`/`join`
/// methods, leaving `host_hub` at its Protocol default.
struct SinglePeerLoopbackTransport {
    network: Arc<LoopbackNetwork>,
}

#[async_trait]
impl P2PTransport for SinglePeerLoopbackTransport {
    async fn host(&self) -> Result<HostedSession, TransportError> {
        LoopbackTransport {
            network: Arc::clone(&self.network),
        }
        .host()
        .await
    }

    async fn join(&self, ticket: &Ticket) -> Result<Arc<dyn PeerSyncSession>, TransportError> {
        LoopbackTransport {
            network: Arc::clone(&self.network),
        }
        .join(ticket)
        .await
    }
}

#[derive(Clone, Copy)]
enum MockTransportMode {
    Hub,
    SinglePeerOnly,
}

/// Factory for the in-memory loopback transport.
pub(crate) struct MockTransportFactory {
    network: Arc<LoopbackNetwork>,
    mode: MockTransportMode,
}

impl MockTransportFactory {
    #[cfg(test)]
    pub(crate) fn new(network: Arc<LoopbackNetwork>) -> Self {
        Self {
            network,
            mode: MockTransportMode::Hub,
        }
    }

    #[cfg(test)]
    pub(crate) fn new_single_peer(network: Arc<LoopbackNetwork>) -> Self {
        Self {
            network,
            mode: MockTransportMode::SinglePeerOnly,
        }
    }
}

impl SyncSessionFactory for MockTransportFactory {
    fn create_transport(&self) -> Arc<dyn P2PTransport> {
        match self.mode {
            MockTransportMode::Hub => Arc::new(LoopbackTransport {
                network: Arc::clone(&self.network),
            }),
            MockTransportMode::SinglePeerOnly => Arc::new(SinglePeerLoopbackTransport {
                network: Arc::clone(&self.network),
            }),
        }
    }
}
