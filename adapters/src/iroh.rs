//! iroh QUIC adapter for [`ports::P2PTransport`] and [`ports::PeerSyncSession`].
//!
//! A host binds an iroh [`Endpoint`] and encodes its [`EndpointAddr`] (endpoint
//! id plus direct addresses and, when available, its relay URL) into an opaque
//! [`Ticket`]. A joiner dials that address with the same ALPN, opens one
//! bidirectional QUIC stream, and both sides exchange length-prefixed opaque
//! frames over it.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use iroh::endpoint::presets;
use iroh::endpoint::{
    Connection, ConnectionError, ReadError, ReadExactError, RecvStream, RelayMode, SendStream,
};
use iroh::{Endpoint, EndpointAddr, SecretKey};
use ports::{
    HostedHub, HostedSession, P2PTransport, PeerSyncHub, PeerSyncSession, SyncFrame,
    SyncSessionFactory, Ticket, TransportError,
};
use tokio::sync::{Mutex, watch};

/// Stable application protocol identifier for groceries sync connections.
const ALPN: &[u8] = b"groceries/sync/1";

/// Human-readable prefix that versions and identifies groceries tickets.
const TICKET_PREFIX: &str = "groceries-ticket-v1:";

/// Prefix written by the joiner before any frames so the host can accept the
/// bidirectional stream before either peer has a frame to send.
const STREAM_PREFACE: &[u8] = b"\0groceries/sync/stream/v1\n";

/// Upper bound for a single frame, protecting the receiver from huge
/// attacker-controlled length prefixes.
const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;

/// How long production hosting waits for a relay/home address before returning
/// a best-effort direct-address ticket.
const RELAY_READY_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TransportMode {
    Relay,
    Local,
}

/// iroh-backed P2P transport.
///
/// [`IrohTransport::new`] uses iroh's relay-capable production defaults.
/// [`IrohTransport::local`] disables relay and DNS/address-lookup services and
/// binds loopback only, which makes it suitable for offline and integration
/// tests.
#[derive(Debug, Clone)]
pub struct IrohTransport {
    mode: TransportMode,
    identity: Option<SecretKey>,
}

impl IrohTransport {
    /// Creates a transport using iroh's normal relay-capable configuration.
    #[must_use]
    pub fn new() -> Self {
        Self {
            mode: TransportMode::Relay,
            identity: None,
        }
    }

    /// Creates a transport restricted to loopback direct addresses with no
    /// relay or DNS dependencies.
    #[must_use]
    pub fn local() -> Self {
        Self {
            mode: TransportMode::Local,
            identity: None,
        }
    }

    /// Creates a relay-capable transport whose endpoint identity is persisted
    /// as a 32-byte secret key at `path`, creating the file and its parent
    /// directories when missing.
    pub fn with_identity(path: impl AsRef<Path>) -> Result<Self, TransportError> {
        let identity = load_or_create_identity(path.as_ref())?;
        Ok(Self {
            mode: TransportMode::Relay,
            identity: Some(identity),
        })
    }

    fn is_local(&self) -> bool {
        self.mode == TransportMode::Local
    }

    fn builder(&self, accepting: bool) -> Result<iroh::endpoint::Builder, TransportError> {
        let mut builder = match self.mode {
            TransportMode::Relay => Endpoint::builder(presets::N0),
            TransportMode::Local => Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Disabled)
                .clear_address_lookup(),
        };

        if let Some(identity) = &self.identity {
            builder = builder.secret_key(identity.clone());
        }

        if accepting {
            builder = builder.alpns(vec![ALPN.to_vec()]);
        }

        if self.is_local() {
            builder = builder
                .clear_ip_transports()
                .bind_addr("127.0.0.1:0")
                .map_err(|error| {
                    TransportError::Bind(format!("could not bind loopback endpoint: {error}"))
                })?;
        }

        Ok(builder)
    }

    async fn create_endpoint(&self, accepting: bool) -> Result<Endpoint, TransportError> {
        self.builder(accepting)?
            .bind()
            .await
            .map_err(|error| TransportError::Bind(format!("could not bind iroh endpoint: {error}")))
    }

    async fn bind_hosted(&self) -> Result<(Endpoint, Ticket), TransportError> {
        let endpoint = self.create_endpoint(true).await?;

        // In production, give the endpoint a brief chance to connect to its
        // home relay so the ticket is reachable across NAT. Offline or local
        // sessions fall back to whatever direct addresses are already present.
        if !self.is_local() {
            let _ = tokio::time::timeout(RELAY_READY_TIMEOUT, endpoint.online()).await;
        }

        let ticket = encode_ticket(&endpoint.addr())?;
        Ok((endpoint, ticket))
    }
}

fn load_or_create_identity(path: &Path) -> Result<SecretKey, TransportError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|error| {
                TransportError::Bind(format!(
                    "could not create identity directory {}: {error}",
                    parent.display()
                ))
            })?;
        }
    }

    match fs::read(path) {
        Ok(bytes) => parse_identity(&bytes, path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let key = SecretKey::generate();
            match OpenOptions::new().write(true).create_new(true).open(path) {
                Ok(mut file) => {
                    file.write_all(&key.to_bytes()).map_err(|error| {
                        TransportError::Bind(format!(
                            "could not write identity file {}: {error}",
                            path.display()
                        ))
                    })?;
                    Ok(key)
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    let bytes = fs::read(path).map_err(|error| {
                        TransportError::Bind(format!(
                            "could not read identity file {}: {error}",
                            path.display()
                        ))
                    })?;
                    parse_identity(&bytes, path)
                }
                Err(error) => Err(TransportError::Bind(format!(
                    "could not create identity file {}: {error}",
                    path.display()
                ))),
            }
        }
        Err(error) => Err(TransportError::Bind(format!(
            "could not read identity file {}: {error}",
            path.display()
        ))),
    }
}

fn parse_identity(bytes: &[u8], path: &Path) -> Result<SecretKey, TransportError> {
    let bytes: [u8; 32] = bytes.try_into().map_err(|_| {
        TransportError::Bind(format!(
            "identity file {} must contain exactly 32 bytes, found {}",
            path.display(),
            bytes.len()
        ))
    })?;
    Ok(SecretKey::from_bytes(&bytes))
}

impl Default for IrohTransport {
    fn default() -> Self {
        Self::new()
    }
}

/// Factory that creates production [`IrohTransport`] instances.
#[derive(Debug, Clone)]
pub struct IrohTransportFactory {
    mode: TransportMode,
    identity: Option<SecretKey>,
}

impl IrohTransportFactory {
    /// Creates a factory for relay-capable production transports.
    #[must_use]
    pub fn new() -> Self {
        Self {
            mode: TransportMode::Relay,
            identity: None,
        }
    }

    /// Creates a factory for offline loopback transports.
    #[must_use]
    pub fn local() -> Self {
        Self {
            mode: TransportMode::Local,
            identity: None,
        }
    }

    /// Creates a factory whose transports share a persisted endpoint identity
    /// loaded from or created at `path`.
    pub fn with_identity(path: impl AsRef<Path>) -> Result<Self, TransportError> {
        let identity = load_or_create_identity(path.as_ref())?;
        Ok(Self {
            mode: TransportMode::Relay,
            identity: Some(identity),
        })
    }
}

impl Default for IrohTransportFactory {
    fn default() -> Self {
        Self::new()
    }
}

impl SyncSessionFactory for IrohTransportFactory {
    fn create_transport(&self) -> Arc<dyn P2PTransport> {
        Arc::new(IrohTransport {
            mode: self.mode,
            identity: self.identity.clone(),
        })
    }
}

#[async_trait]
impl P2PTransport for IrohTransport {
    async fn host(&self) -> Result<HostedSession, TransportError> {
        let (endpoint, ticket) = self.bind_hosted().await?;

        let (setup_tx, setup_rx) = watch::channel(SetupState::Pending);
        let accept_endpoint = endpoint.clone();
        let accept_task = tokio::spawn(async move {
            let state = match accept_host_stream(&accept_endpoint).await {
                Ok(pair) => SetupState::Ready(Arc::new(pair)),
                Err(error) => SetupState::Failed(error),
            };
            let _ = setup_tx.send(state);
        });

        let session = Arc::new(Session {
            endpoint: Some(endpoint),
            setup_rx,
            closed: AtomicBool::new(false),
            accept_task: std::sync::Mutex::new(Some(accept_task)),
        });

        Ok(HostedSession::new(ticket, session))
    }

    async fn host_hub(&self) -> Result<HostedHub, TransportError> {
        let (endpoint, ticket) = self.bind_hosted().await?;
        let (close_tx, _) = watch::channel(false);
        let hub = Arc::new(Hub {
            endpoint,
            closed: AtomicBool::new(false),
            close_tx,
        });
        Ok(HostedHub::new(ticket, hub))
    }

    async fn join(&self, ticket: &Ticket) -> Result<Arc<dyn PeerSyncSession>, TransportError> {
        // Parse the ticket before binding anything so malformed input fails
        // fast and never touches the network.
        let address = decode_ticket(ticket)?;

        let endpoint = self
            .create_endpoint(false)
            .await
            .map_err(|error| match error {
                TransportError::Bind(message) => TransportError::Connect(message),
                other => other,
            })?;

        let connection = endpoint.connect(address, ALPN).await.map_err(|error| {
            TransportError::Connect(format!("could not connect to host: {error}"))
        })?;

        let (mut send, recv) = connection.open_bi().await.map_err(|error| {
            TransportError::Connect(format!("could not open sync stream: {error}"))
        })?;

        // Make the lazily-created bidirectional stream visible to the host
        // immediately, even if the host has not sent a frame yet.
        send.write_all(STREAM_PREFACE).await.map_err(|error| {
            TransportError::Connect(format!("could not start sync stream: {error}"))
        })?;

        let pair = Arc::new(StreamPair {
            connection,
            send: Mutex::new(send),
            recv: Mutex::new(recv),
        });
        let (setup_tx, setup_rx) = watch::channel(SetupState::Ready(pair));
        drop(setup_tx);

        let session = Arc::new(Session {
            endpoint: Some(endpoint),
            setup_rx,
            closed: AtomicBool::new(false),
            accept_task: std::sync::Mutex::new(None),
        });

        Ok(session)
    }
}

struct Hub {
    endpoint: Endpoint,
    closed: AtomicBool,
    close_tx: watch::Sender<bool>,
}

#[async_trait]
impl PeerSyncHub for Hub {
    async fn accept(&self) -> Result<Arc<dyn PeerSyncSession>, TransportError> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(TransportError::Closed);
        }

        let mut close_rx = self.close_tx.subscribe();
        let pair = tokio::select! {
            () = async {
                if *close_rx.borrow_and_update() {
                    return;
                }
                let _ = close_rx.changed().await;
            } => return Err(TransportError::Closed),
            result = accept_host_stream(&self.endpoint) => result?,
        };

        if self.closed.load(Ordering::SeqCst) {
            return Err(TransportError::Closed);
        }

        let (setup_tx, setup_rx) = watch::channel(SetupState::Ready(Arc::new(pair)));
        drop(setup_tx);
        Ok(Arc::new(Session {
            endpoint: None,
            setup_rx,
            closed: AtomicBool::new(false),
            accept_task: std::sync::Mutex::new(None),
        }))
    }

    async fn close(&self) -> Result<(), TransportError> {
        if self.closed.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        let _ = self.close_tx.send_replace(true);
        self.endpoint.close().await;
        Ok(())
    }
}

fn encode_ticket(address: &EndpointAddr) -> Result<Ticket, TransportError> {
    let payload = serde_json::to_string(address)
        .map_err(|error| TransportError::Bind(format!("could not encode ticket: {error}")))?;
    Ticket::parse(format!("{TICKET_PREFIX}{payload}"))
        .map_err(|error| TransportError::Bind(format!("could not construct ticket: {error}")))
}

fn decode_ticket(ticket: &Ticket) -> Result<EndpointAddr, TransportError> {
    let value = ticket.as_str();
    let Some(payload) = value.strip_prefix(TICKET_PREFIX) else {
        return Err(TransportError::InvalidTicket(
            "ticket is not a groceries sync ticket".to_owned(),
        ));
    };

    if payload.trim().is_empty() {
        return Err(TransportError::InvalidTicket(
            "ticket payload is empty".to_owned(),
        ));
    }

    serde_json::from_str::<EndpointAddr>(payload)
        .map_err(|error| TransportError::InvalidTicket(format!("could not parse ticket: {error}")))
}

async fn accept_host_stream(endpoint: &Endpoint) -> Result<StreamPair, TransportError> {
    let incoming = endpoint.accept().await.ok_or(TransportError::Closed)?;

    let connection = incoming.await.map_err(|error| {
        TransportError::Connect(format!("could not accept peer connection: {error}"))
    })?;

    let (send, mut recv) = connection.accept_bi().await.map_err(|error| {
        TransportError::Connect(format!("could not accept peer sync stream: {error}"))
    })?;

    let mut preface = [0u8; STREAM_PREFACE.len()];
    recv.read_exact(&mut preface).await.map_err(|error| {
        TransportError::Protocol(format!("missing sync stream preface: {error}"))
    })?;
    if preface.as_slice() != STREAM_PREFACE {
        return Err(TransportError::Protocol(
            "invalid sync stream preface".to_owned(),
        ));
    }

    Ok(StreamPair {
        connection,
        send: Mutex::new(send),
        recv: Mutex::new(recv),
    })
}

struct StreamPair {
    connection: Connection,
    send: Mutex<SendStream>,
    recv: Mutex<RecvStream>,
}

#[derive(Clone)]
enum SetupState {
    Pending,
    Ready(Arc<StreamPair>),
    Failed(TransportError),
}

struct Session {
    endpoint: Option<Endpoint>,
    setup_rx: watch::Receiver<SetupState>,
    closed: AtomicBool,
    accept_task: std::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl Session {
    fn abort_accept_task(&self) {
        if let Ok(mut guard) = self.accept_task.lock() {
            if let Some(handle) = guard.take() {
                handle.abort();
            }
        }
    }

    async fn streams(&self) -> Result<Arc<StreamPair>, TransportError> {
        let mut setup_rx = self.setup_rx.clone();
        loop {
            let state = { setup_rx.borrow_and_update().clone() };
            match state {
                SetupState::Pending => {}
                SetupState::Ready(pair) => return Ok(pair),
                SetupState::Failed(error) => {
                    if self.closed.load(Ordering::SeqCst) {
                        return Err(TransportError::Closed);
                    }
                    return Err(error);
                }
            }

            if self.closed.load(Ordering::SeqCst) {
                return Err(TransportError::Closed);
            }

            if setup_rx.changed().await.is_err() {
                return Err(TransportError::Closed);
            }
        }
    }

    async fn send_frame_inner(&self, frame: SyncFrame) -> Result<(), TransportError> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(TransportError::Closed);
        }

        let bytes = frame.into_bytes();
        let length = u32::try_from(bytes.len()).map_err(|_| {
            TransportError::Send(format!(
                "frame of {} bytes exceeds the maximum frame size",
                bytes.len()
            ))
        })?;
        if bytes.len() > MAX_FRAME_BYTES {
            return Err(TransportError::Send(format!(
                "frame of {} bytes exceeds the maximum of {MAX_FRAME_BYTES} bytes",
                bytes.len()
            )));
        }

        let pair = self.streams().await?;

        // A single send lock keeps the length prefix and payload of one frame
        // contiguous while leaving the receive side independent.
        let mut send = pair.send.lock().await;
        if self.closed.load(Ordering::SeqCst) {
            return Err(TransportError::Closed);
        }

        send.write_all(&length.to_be_bytes())
            .await
            .map_err(|error| TransportError::Send(error.to_string()))?;
        if !bytes.is_empty() {
            send.write_all(&bytes)
                .await
                .map_err(|error| TransportError::Send(error.to_string()))?;
        }
        Ok(())
    }

    async fn recv_frame_inner(&self) -> Result<Option<SyncFrame>, TransportError> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(TransportError::Closed);
        }

        let pair = self.streams().await?;
        let mut recv = pair.recv.lock().await;

        let mut header = [0u8; 4];
        match recv.read_exact(&mut header).await {
            Ok(()) => {}
            Err(ReadExactError::FinishedEarly(0)) => return Ok(None),
            Err(ReadExactError::FinishedEarly(read)) => {
                return Err(TransportError::Receive(format!(
                    "peer closed after {read} of 4 frame length bytes"
                )));
            }
            Err(ReadExactError::ReadError(error)) => {
                if is_clean_peer_close(&error) {
                    return Ok(None);
                }
                return Err(TransportError::Receive(error.to_string()));
            }
        }

        let length = u32::from_be_bytes(header) as usize;
        if length > MAX_FRAME_BYTES {
            return Err(TransportError::Protocol(format!(
                "frame length {length} exceeds the maximum of {MAX_FRAME_BYTES} bytes"
            )));
        }

        let mut bytes = vec![0u8; length];
        if length > 0 {
            match recv.read_exact(&mut bytes).await {
                Ok(()) => {}
                Err(ReadExactError::FinishedEarly(read)) => {
                    return Err(TransportError::Receive(format!(
                        "peer closed after {read} of {length} frame bytes"
                    )));
                }
                Err(ReadExactError::ReadError(error)) => {
                    if is_clean_peer_close(&error) {
                        return Err(TransportError::Receive(
                            "peer closed in the middle of a frame".to_owned(),
                        ));
                    }
                    return Err(TransportError::Receive(error.to_string()));
                }
            }
        }

        Ok(Some(SyncFrame::new(bytes)))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.abort_accept_task();
    }
}

#[async_trait]
impl PeerSyncSession for Session {
    async fn send_frame(&self, frame: SyncFrame) -> Result<(), TransportError> {
        self.send_frame_inner(frame).await
    }

    async fn recv_frame(&self) -> Result<Option<SyncFrame>, TransportError> {
        self.recv_frame_inner().await
    }

    async fn close(&self) -> Result<(), TransportError> {
        if self.closed.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        self.abort_accept_task();

        let pair = {
            let state = self.setup_rx.borrow();
            match &*state {
                SetupState::Ready(pair) => Some(Arc::clone(pair)),
                SetupState::Pending | SetupState::Failed(_) => None,
            }
        };

        if let Some(pair) = pair {
            // Signal EOF to the peer when possible; the connection close below
            // is what actually ends the endpoint and wakes pending reads.
            if let Ok(mut send) = pair.send.try_lock() {
                let _ = send.finish();
            }
            pair.connection.close(0u32.into(), b"session closed");
        }

        if let Some(endpoint) = &self.endpoint {
            endpoint.close().await;
        }
        Ok(())
    }
}

fn is_clean_peer_close(error: &ReadError) -> bool {
    matches!(
        error,
        ReadError::ConnectionLost(ConnectionError::ApplicationClosed(close))
            if close.error_code == 0u32.into()
    )
}
