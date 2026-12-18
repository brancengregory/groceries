//! Concrete adapters for the grocery ports.
//!
//! `loro` implements the CRDT store and `iroh` implements the QUIC transport.
//! Adapter crate types stay inside their modules; callers depend on `domain`
//! records and `ports` traits only.

pub mod iroh;
pub mod loro;

use std::sync::Arc;

use ports::{GroceryStore, SyncSessionFactory};

/// Creates the default local-first store backed by the CRDT adapter.
#[must_use]
pub fn new_grocery_store() -> Arc<dyn GroceryStore> {
    Arc::new(loro::LoroGroceryStore::new())
}

/// Creates the default relay-capable P2P transport factory.
#[must_use]
pub fn new_transport_factory() -> Arc<dyn SyncSessionFactory> {
    Arc::new(iroh::IrohTransportFactory::new())
}

/// Creates a loopback-only transport factory for offline tests and demos.
#[must_use]
pub fn new_loopback_transport_factory() -> Arc<dyn SyncSessionFactory> {
    Arc::new(iroh::IrohTransportFactory::local())
}
