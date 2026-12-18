//! Local-first store port: commands in, ordered items and opaque CRDT bytes out.

use std::fmt;
use std::sync::Arc;

use domain::{DomainError, GroceryCommand, GroceryItem};

/// Identifies a change subscription so callers can cancel it.
pub type SubscriptionId = u64;

/// Called after a store mutation committed, whether local or imported.
///
/// Listeners should return quickly; UIs typically mark themselves dirty and
/// fetch [`GroceryStore::list_items`] on their own thread.
pub type ChangeListener = Arc<dyn Fn() + Send + Sync + 'static>;

/// An opaque snapshot of a store replica.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrdtSnapshot(Vec<u8>);

impl CrdtSnapshot {
    #[must_use]
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

/// An opaque batch of CRDT operations exchanged between peers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrdtDelta(Vec<u8>);

impl CrdtDelta {
    #[must_use]
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

/// An opaque encoded version vector understood by one store implementation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionVector(Vec<u8>);

impl VersionVector {
    #[must_use]
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

/// The delta to put on the wire plus the version it brings a peer up to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeltaBatch {
    pub delta: CrdtDelta,
    pub version: VersionVector,
}

/// Errors reported by a store adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    Domain(DomainError),
    Encoding(String),
    Decoding(String),
    UnknownSubscription(SubscriptionId),
    Backend(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Domain(error) => error.fmt(formatter),
            Self::Encoding(message) => write!(formatter, "could not encode store state: {message}"),
            Self::Decoding(message) => write!(formatter, "could not decode store state: {message}"),
            Self::UnknownSubscription(id) => write!(formatter, "unknown subscription: {id}"),
            Self::Backend(message) => write!(formatter, "store backend error: {message}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<DomainError> for StoreError {
    fn from(error: DomainError) -> Self {
        Self::Domain(error)
    }
}

/// A local-first, CRDT-backed grocery list.
///
/// Implementations own ordering: [`list_items`](Self::list_items) returns
/// items sorted by ascending `order` with `order` equal to the zero-based
/// position. Every successful local command and every imported update that
/// changes state notifies all current listeners.
pub trait GroceryStore: Send + Sync {
    /// Applies one mutation, validating it against the current list.
    fn apply(&self, command: GroceryCommand) -> Result<(), StoreError>;

    /// Returns the current list in display order.
    fn list_items(&self) -> Result<Vec<GroceryItem>, StoreError>;

    /// Exports the current replica for persistence or for seeding a new peer.
    fn export_snapshot(&self) -> Result<CrdtSnapshot, StoreError>;

    /// Merges a snapshot previously produced by [`export_snapshot`](Self::export_snapshot).
    ///
    /// Intended for startup restore; merging into an empty store loads it.
    fn import_snapshot(&self, snapshot: &CrdtSnapshot) -> Result<(), StoreError>;

    /// Exports operations committed since `since`.
    ///
    /// Passing `None` exports the complete history. The returned
    /// [`DeltaBatch::version`] is the version the receiver reaches after
    /// importing the delta, so the caller can pass it as the next `since`.
    fn export_delta(&self, since: Option<&VersionVector>) -> Result<DeltaBatch, StoreError>;

    /// Merges a delta and returns the local version vector after the merge.
    fn import_delta(&self, delta: &CrdtDelta) -> Result<VersionVector, StoreError>;

    /// Registers a listener for local and remote changes.
    fn subscribe(&self, listener: ChangeListener) -> Result<SubscriptionId, StoreError>;

    /// Cancels a listener previously returned by [`subscribe`](Self::subscribe).
    fn unsubscribe(&self, subscription: SubscriptionId) -> Result<(), StoreError>;
}
