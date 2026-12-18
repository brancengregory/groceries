//! Transport port: host/join tickets and bidirectional opaque frames.

use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use async_trait::async_trait;

/// A shareable ticket that tells a peer how to reach a host.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Ticket(String);

impl Ticket {
    /// Trims a user-supplied ticket and rejects an empty value.
    pub fn parse(value: impl Into<String>) -> Result<Self, TransportError> {
        let value = value.into();
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(TransportError::InvalidTicket(
                "ticket must not be empty".to_owned(),
            ));
        }
        Ok(Self(trimmed.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Ticket {
    type Err = TransportError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl fmt::Display for Ticket {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// One binary frame sent over a peer session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncFrame(Vec<u8>);

impl SyncFrame {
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

/// Errors reported by a transport adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    InvalidTicket(String),
    Bind(String),
    Connect(String),
    Send(String),
    Receive(String),
    Closed,
    Protocol(String),
}

impl fmt::Display for TransportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTicket(message) => write!(formatter, "invalid ticket: {message}"),
            Self::Bind(message) => write!(formatter, "could not host a session: {message}"),
            Self::Connect(message) => write!(formatter, "could not join session: {message}"),
            Self::Send(message) => write!(formatter, "could not send frame: {message}"),
            Self::Receive(message) => write!(formatter, "could not receive frame: {message}"),
            Self::Closed => formatter.write_str("peer session is closed"),
            Self::Protocol(message) => write!(formatter, "sync protocol error: {message}"),
        }
    }
}

impl std::error::Error for TransportError {}

/// An established or pending peer channel carrying opaque binary frames.
///
/// A hosted session returned by [`P2PTransport::host`] becomes usable once a
/// peer joins; adapters may buffer or await connection inside these methods.
#[async_trait]
pub trait PeerSyncSession: Send + Sync {
    async fn send_frame(&self, frame: SyncFrame) -> Result<(), TransportError>;

    /// Receives the next frame, or `None` when the peer closes cleanly.
    async fn recv_frame(&self) -> Result<Option<SyncFrame>, TransportError>;

    async fn close(&self) -> Result<(), TransportError>;
}

/// The shareable ticket and session half of a hosted peer.
pub struct HostedSession {
    ticket: Ticket,
    session: Arc<dyn PeerSyncSession>,
}

impl HostedSession {
    #[must_use]
    pub fn new(ticket: Ticket, session: Arc<dyn PeerSyncSession>) -> Self {
        Self { ticket, session }
    }

    #[must_use]
    pub fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    #[must_use]
    pub fn session(&self) -> Arc<dyn PeerSyncSession> {
        Arc::clone(&self.session)
    }

    #[must_use]
    pub fn into_parts(self) -> (Ticket, Arc<dyn PeerSyncSession>) {
        (self.ticket, self.session)
    }
}

/// The accepting half of a multi-peer hosted endpoint.
///
/// One stable ticket can be shared by many peers. Each call to [`accept`] waits
/// for the next peer to connect and returns the session for that peer.
#[async_trait]
pub trait PeerSyncHub: Send + Sync {
    /// Waits for the next peer and returns its sync session.
    async fn accept(&self) -> Result<Arc<dyn PeerSyncSession>, TransportError>;

    /// Stops accepting new peers and releases the listening endpoint.
    async fn close(&self) -> Result<(), TransportError>;
}

/// A shareable ticket and multi-peer acceptor for an always-on anchor.
pub struct HostedHub {
    ticket: Ticket,
    hub: Arc<dyn PeerSyncHub>,
}

impl HostedHub {
    #[must_use]
    pub fn new(ticket: Ticket, hub: Arc<dyn PeerSyncHub>) -> Self {
        Self { ticket, hub }
    }

    #[must_use]
    pub fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    #[must_use]
    pub fn hub(&self) -> Arc<dyn PeerSyncHub> {
        Arc::clone(&self.hub)
    }

    #[must_use]
    pub fn into_parts(self) -> (Ticket, Arc<dyn PeerSyncHub>) {
        (self.ticket, self.hub)
    }
}

/// Binds hosts and dials peers over some P2P network.
#[async_trait]
pub trait P2PTransport: Send + Sync {
    /// Binds a listening endpoint and returns its ticket plus the session that
    /// will carry frames once one peer joins.
    async fn host(&self) -> Result<HostedSession, TransportError>;

    /// Binds a listening endpoint that accepts many peers on one shareable
    /// ticket, for an always-on anchor.
    async fn host_hub(&self) -> Result<HostedHub, TransportError> {
        Err(TransportError::Protocol(
            "transport does not support multi-peer hosting".to_owned(),
        ))
    }

    /// Connects to the host named by `ticket` and returns the peer session.
    async fn join(&self, ticket: &Ticket) -> Result<Arc<dyn PeerSyncSession>, TransportError>;
}

/// Creates the transport used by one app instance.
///
/// The FFI facade depends on this factory rather than constructing a concrete
/// transport, which keeps the facade testable with an in-memory transport.
pub trait SyncSessionFactory: Send + Sync {
    fn create_transport(&self) -> Arc<dyn P2PTransport>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticket_trims_and_displays() {
        let ticket = Ticket::parse("  grocery-ticket  ").expect("a non-empty ticket parses");
        assert_eq!(ticket.as_str(), "grocery-ticket");
        assert_eq!(ticket.to_string(), "grocery-ticket");
    }

    #[test]
    fn blank_ticket_is_rejected() {
        assert!(matches!(
            Ticket::parse(" \n "),
            Err(TransportError::InvalidTicket(_))
        ));
        assert!("".parse::<Ticket>().is_err());
    }

    #[test]
    fn frames_round_trip_bytes() {
        let frame = SyncFrame::new(vec![0, 1, 2, 255]);
        assert_eq!(frame.as_bytes(), &[0, 1, 2, 255]);
        assert_eq!(frame.into_bytes(), vec![0, 1, 2, 255]);
    }
}
