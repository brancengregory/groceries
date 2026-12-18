//! Ports the grocery application needs from its adapters.
//!
//! The traits here are deliberately free of CRDT, transport, FFI, and UI
//! types. Concrete adapters live in the `adapters` crate; the FFI facade and
//! shells depend on these traits and on `domain` records only.

pub mod store;
pub mod transport;

pub use store::{
    ChangeListener, CrdtDelta, CrdtSnapshot, DeltaBatch, GroceryStore, StoreError, SubscriptionId,
    VersionVector,
};
pub use transport::{
    HostedHub, HostedSession, P2PTransport, PeerSyncHub, PeerSyncSession, SyncFrame,
    SyncSessionFactory, Ticket, TransportError,
};
