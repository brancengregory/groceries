//! Concrete adapters for the grocery ports.
//!
//! `loro` implements the CRDT store and `iroh` implements the QUIC transport.
//! Adapter crate types stay inside their modules; callers depend on `domain`
//! records and `ports` traits only.
//!
//! The default `p2p` feature pulls in `iroh`. Platforms iroh cannot build for —
//! watchOS, whose `netdev` dependency has no watchOS support — compile without
//! it and get the unavailable transport instead.

#[cfg(feature = "p2p")]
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
#[cfg(feature = "p2p")]
pub fn new_transport_factory() -> Arc<dyn SyncSessionFactory> {
    Arc::new(iroh::IrohTransportFactory::new())
}

/// Creates the default relay-capable P2P transport factory.
#[must_use]
#[cfg(not(feature = "p2p"))]
pub fn new_transport_factory() -> Arc<dyn SyncSessionFactory> {
    Arc::new(unavailable::UnavailableTransportFactory)
}

/// Creates a loopback-only transport factory for offline tests and demos.
#[must_use]
#[cfg(feature = "p2p")]
pub fn new_loopback_transport_factory() -> Arc<dyn SyncSessionFactory> {
    Arc::new(iroh::IrohTransportFactory::local())
}

/// Creates a loopback-only transport factory for offline tests and demos.
#[must_use]
#[cfg(not(feature = "p2p"))]
pub fn new_loopback_transport_factory() -> Arc<dyn SyncSessionFactory> {
    Arc::new(unavailable::UnavailableTransportFactory)
}

/// Transport used on platforms where the iroh P2P stack does not build.
#[cfg(not(feature = "p2p"))]
mod unavailable {
    use std::sync::Arc;

    use async_trait::async_trait;
    use ports::{
        HostedHub, HostedSession, P2PTransport, PeerSyncSession, SyncSessionFactory, Ticket,
        TransportError,
    };

    pub(super) struct UnavailableTransportFactory;

    impl SyncSessionFactory for UnavailableTransportFactory {
        fn create_transport(&self) -> Arc<dyn P2PTransport> {
            Arc::new(UnavailableTransport)
        }
    }

    struct UnavailableTransport;

    #[async_trait]
    impl P2PTransport for UnavailableTransport {
        async fn host(&self) -> Result<HostedSession, TransportError> {
            Err(unavailable())
        }

        async fn host_hub(&self) -> Result<HostedHub, TransportError> {
            Err(unavailable())
        }

        async fn join(&self, _ticket: &Ticket) -> Result<Arc<dyn PeerSyncSession>, TransportError> {
            Err(unavailable())
        }
    }

    fn unavailable() -> TransportError {
        TransportError::Protocol("peer sync is not available in this build".to_owned())
    }
}
