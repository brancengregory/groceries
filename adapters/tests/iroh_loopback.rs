use std::sync::Arc;
use std::time::Duration;

use adapters::iroh::{IrohTransport, IrohTransportFactory};
use ports::{P2PTransport, PeerSyncSession, SyncFrame, SyncSessionFactory, Ticket, TransportError};
use tokio::time::timeout;

const TEST_TIMEOUT: Duration = Duration::from_secs(15);

fn sample_frame(seed: u8, len: usize) -> Vec<u8> {
    // Deterministic non-UTF8 bytes, including NULs and high bytes.
    (0..len)
        .map(|index| ((index as u8).wrapping_mul(31).wrapping_add(seed)) | 0x80)
        .collect()
}

async fn send_frames(
    session: Arc<dyn PeerSyncSession>,
    frames: Vec<Vec<u8>>,
) -> Result<(), TransportError> {
    for bytes in frames {
        session.send_frame(SyncFrame::new(bytes)).await?;
    }
    Ok(())
}

async fn recv_frames(
    session: Arc<dyn PeerSyncSession>,
    count: usize,
) -> Result<Vec<Vec<u8>>, TransportError> {
    let mut received = Vec::with_capacity(count);
    for _ in 0..count {
        let frame = session
            .recv_frame()
            .await?
            .ok_or_else(|| TransportError::Receive("unexpected clean EOF".to_owned()))?;
        received.push(frame.into_bytes());
    }
    Ok(received)
}

#[tokio::test]
async fn loopback_exchanges_frames_and_closes_cleanly() {
    timeout(TEST_TIMEOUT, async {
        let host_transport = IrohTransport::local();
        let join_transport = IrohTransport::local();

        let hosted = host_transport.host().await.expect("host binds");
        let ticket = Ticket::parse(hosted.ticket().as_str()).expect("ticket re-parses");
        let host_session = hosted.session();

        // Host send before join must not deadlock: it waits for the joiner,
        // then delivers the first frame.
        let host_first = host_session.clone();
        let host_first_task = tokio::spawn(async move {
            host_first
                .send_frame(SyncFrame::new(b"host-before-join".to_vec()))
                .await
        });
        tokio::task::yield_now().await;

        let join_session = join_transport.join(&ticket).await.expect("joiner connects");
        let first = join_session
            .recv_frame()
            .await
            .expect("first frame receives")
            .expect("first frame is present");
        assert_eq!(first.as_bytes(), b"host-before-join");
        host_first_task
            .await
            .expect("send task joins")
            .expect("host first send succeeds");

        // Arbitrary binary frames in both directions: empty, small, non-UTF8,
        // and larger than 64 KiB.
        let host_frames = vec![
            Vec::new(),
            vec![0, 255, 1, 254, 0x80],
            sample_frame(7, 128 * 1024),
            b"tail".to_vec(),
        ];
        let join_frames = vec![
            vec![0xde, 0xad, 0xbe, 0xef],
            Vec::new(),
            sample_frame(19, 96 * 1024 + 17),
            vec![0x00],
        ];

        let host_send = send_frames(host_session.clone(), host_frames.clone());
        let host_recv = recv_frames(host_session.clone(), join_frames.len());
        let join_send = send_frames(join_session.clone(), join_frames.clone());
        let join_recv = recv_frames(join_session.clone(), host_frames.len());

        let (host_sent, host_received, join_sent, join_received) =
            tokio::join!(host_send, host_recv, join_send, join_recv);
        host_sent.expect("host sends");
        join_sent.expect("join sends");
        assert_eq!(host_received.expect("host receives"), join_frames);
        assert_eq!(join_received.expect("join receives"), host_frames);

        // Closing one side lets the other recv cleanly observe EOF.
        join_session.close().await.expect("join closes");
        let eof = host_session
            .recv_frame()
            .await
            .expect("recv after peer close succeeds");
        assert_eq!(eof, None, "clean close yields Ok(None)");

        // Closed sessions are idempotent and reject further operations.
        assert_eq!(
            join_session.send_frame(SyncFrame::new(vec![1])).await,
            Err(TransportError::Closed)
        );
        assert_eq!(join_session.recv_frame().await, Err(TransportError::Closed));
        join_session.close().await.expect("close is idempotent");

        host_session.close().await.expect("host closes");
        assert_eq!(
            host_session.send_frame(SyncFrame::new(vec![1])).await,
            Err(TransportError::Closed)
        );
        assert_eq!(host_session.recv_frame().await, Err(TransportError::Closed));
    })
    .await
    .expect("loopback transport test timed out");
}

#[tokio::test]
async fn host_close_is_observed_as_clean_eof_by_joiner() {
    timeout(TEST_TIMEOUT, async {
        let transport = IrohTransport::local();
        let hosted = transport.host().await.expect("host binds");
        let ticket = Ticket::parse(hosted.ticket().as_str()).expect("ticket parses");
        let join_session = transport.join(&ticket).await.expect("joiner connects");
        let host_session = hosted.session();

        host_session
            .send_frame(SyncFrame::new(b"one".to_vec()))
            .await
            .expect("host sends");
        let received = join_session
            .recv_frame()
            .await
            .expect("join receives")
            .expect("frame present");
        assert_eq!(received.as_bytes(), b"one");

        host_session.close().await.expect("host closes");
        assert_eq!(
            join_session.recv_frame().await.expect("recv succeeds"),
            None,
            "peer close is observed as clean EOF"
        );

        join_session.close().await.expect("join closes");
    })
    .await
    .expect("host-close test timed out");
}

#[tokio::test]
async fn invalid_tickets_map_to_invalid_ticket() {
    let transport = IrohTransport::local();

    let garbage = Ticket::parse("not a real ticket").expect("non-empty ticket");
    assert!(matches!(
        transport.join(&garbage).await,
        Err(TransportError::InvalidTicket(_))
    ));

    let bad_json = Ticket::parse("groceries-ticket-v1:{not json").expect("non-empty ticket");
    assert!(matches!(
        transport.join(&bad_json).await,
        Err(TransportError::InvalidTicket(_))
    ));

    let wrong_shape = Ticket::parse("groceries-ticket-v1:{}").expect("non-empty ticket");
    assert!(matches!(
        transport.join(&wrong_shape).await,
        Err(TransportError::InvalidTicket(_))
    ));

    let empty_payload = Ticket::parse("groceries-ticket-v1:   ").expect("non-empty ticket");
    assert!(matches!(
        transport.join(&empty_payload).await,
        Err(TransportError::InvalidTicket(_))
    ));

    assert!(matches!(
        Ticket::parse("   "),
        Err(TransportError::InvalidTicket(_))
    ));
}

#[tokio::test]
async fn factory_builds_transport() {
    let factory = IrohTransportFactory::new();
    let _transport = factory.create_transport();
    let _default_factory = IrohTransportFactory::default();
    let _default_transport = IrohTransport::default();
    let local_factory = IrohTransportFactory::local();
    let _local_transport = local_factory.create_transport();
}

#[tokio::test]
async fn local_hub_serves_two_peers_independently_and_close_stops_accepts() {
    timeout(TEST_TIMEOUT, async {
        let hosted = IrohTransport::local().host_hub().await.expect("hub binds");
        let ticket = Ticket::parse(hosted.ticket().as_str()).expect("ticket parses");
        let hub = hosted.hub();

        // Peer A joins first.
        let ticket_a = ticket.clone();
        let join_a_task = tokio::spawn(async move { IrohTransport::local().join(&ticket_a).await });
        let host_a = hub.accept().await.expect("accepts first peer");
        let join_a = join_a_task
            .await
            .expect("join task joins")
            .expect("peer A connects");

        // Peer B joins the same ticket while peer A is live.
        let ticket_b = ticket.clone();
        let join_b_task = tokio::spawn(async move { IrohTransport::local().join(&ticket_b).await });
        let host_b = hub.accept().await.expect("accepts second peer");
        let join_b = join_b_task
            .await
            .expect("join task joins")
            .expect("peer B connects");

        let host_a_frames = vec![Vec::new(), sample_frame(3, 128 * 1024), vec![0, 255, 0x80]];
        let join_a_frames = vec![sample_frame(11, 64 * 1024 + 3), b"peer-a".to_vec()];
        let host_b_frames = vec![b"peer-b-first".to_vec(), sample_frame(23, 96 * 1024)];
        let join_b_frames = vec![Vec::new(), sample_frame(29, 17)];

        let (ha_sent, ja_recv, ha_recv, ja_sent, hb_sent, jb_recv, hb_recv, jb_sent) = tokio::join!(
            send_frames(host_a.clone(), host_a_frames.clone()),
            recv_frames(join_a.clone(), host_a_frames.len()),
            recv_frames(host_a.clone(), join_a_frames.len()),
            send_frames(join_a.clone(), join_a_frames.clone()),
            send_frames(host_b.clone(), host_b_frames.clone()),
            recv_frames(join_b.clone(), host_b_frames.len()),
            recv_frames(host_b.clone(), join_b_frames.len()),
            send_frames(join_b.clone(), join_b_frames.clone()),
        );
        ha_sent.expect("host A sends");
        ja_sent.expect("join A sends");
        hb_sent.expect("host B sends");
        jb_sent.expect("join B sends");
        assert_eq!(ja_recv.expect("join A receives"), host_a_frames);
        assert_eq!(ha_recv.expect("host A receives"), join_a_frames);
        assert_eq!(jb_recv.expect("join B receives"), host_b_frames);
        assert_eq!(hb_recv.expect("host B receives"), join_b_frames);

        // Closing peer A only ends its own session.
        join_a.close().await.expect("peer A closes");
        assert_eq!(
            host_a.recv_frame().await.expect("host A sees EOF"),
            None,
            "peer A close is observed as clean EOF"
        );
        host_a.close().await.expect("host closes A");

        // Peer B keeps exchanging frames after A is gone.
        host_b
            .send_frame(SyncFrame::new(b"still-open".to_vec()))
            .await
            .expect("host B sends after A closes");
        let frame = join_b
            .recv_frame()
            .await
            .expect("join B receives after A closes")
            .expect("frame present");
        assert_eq!(frame.as_bytes(), b"still-open");
        join_b
            .send_frame(SyncFrame::new(b"reply-b".to_vec()))
            .await
            .expect("join B sends after A closes");
        let frame = host_b
            .recv_frame()
            .await
            .expect("host B receives after A closes")
            .expect("frame present");
        assert_eq!(frame.as_bytes(), b"reply-b");

        // The hub still accepts new peers after one peer disconnected.
        let ticket_c = ticket.clone();
        let join_c_task = tokio::spawn(async move { IrohTransport::local().join(&ticket_c).await });
        let host_c = hub.accept().await.expect("accepts third peer");
        let join_c = join_c_task
            .await
            .expect("join task joins")
            .expect("peer C connects");
        host_c
            .send_frame(SyncFrame::new(b"hello-c".to_vec()))
            .await
            .expect("host C sends");
        let frame = join_c
            .recv_frame()
            .await
            .expect("join C receives")
            .expect("frame present");
        assert_eq!(frame.as_bytes(), b"hello-c");
        join_c.close().await.expect("peer C closes");
        host_c.close().await.expect("host closes C");

        join_b.close().await.expect("peer B closes");
        host_b.close().await.expect("host closes B");

        // Closing the hub stops pending and future accepts.
        let pending_accept = {
            let hub = hub.clone();
            tokio::spawn(async move { hub.accept().await })
        };
        tokio::task::yield_now().await;
        hub.close().await.expect("hub closes");
        let pending = pending_accept
            .await
            .expect("pending accept joins")
            .map(|_| ());
        assert_eq!(
            pending,
            Err(TransportError::Closed),
            "pending accept ends with Closed"
        );
        let after_close = hub.accept().await.map(|_| ());
        assert_eq!(
            after_close,
            Err(TransportError::Closed),
            "accept after close ends with Closed"
        );
        hub.close().await.expect("hub close is idempotent");
    })
    .await
    .expect("hub test timed out");
}

fn ticket_endpoint_id(ticket: &Ticket) -> iroh::EndpointId {
    let payload = ticket
        .as_str()
        .strip_prefix("groceries-ticket-v1:")
        .expect("ticket has groceries prefix");
    let address: iroh::EndpointAddr =
        serde_json::from_str(payload).expect("ticket payload is an endpoint address");
    address.id
}

#[tokio::test]
async fn with_identity_persists_endpoint_id_across_transports() {
    timeout(Duration::from_secs(30), async {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("nested").join("anchor.identity");

        let first = IrohTransport::with_identity(&path).expect("creates identity");
        let bytes = std::fs::read(&path).expect("identity file exists");
        assert_eq!(bytes.len(), 32, "identity file holds a 32-byte secret key");

        let second = IrohTransportFactory::with_identity(&path)
            .expect("reads identity")
            .create_transport();

        let hosted_first = first.host().await.expect("first host binds");
        let hosted_second = second.host().await.expect("second host binds");
        let first_id = ticket_endpoint_id(hosted_first.ticket());
        let second_id = ticket_endpoint_id(hosted_second.ticket());
        assert_eq!(
            first_id, second_id,
            "identity persists the same endpoint id across transports"
        );

        hosted_first.session().close().await.expect("first closes");
        hosted_second
            .session()
            .close()
            .await
            .expect("second closes");
    })
    .await
    .expect("identity test timed out");
}
