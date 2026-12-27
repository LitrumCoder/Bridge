//! Integration tests for network resilience: Happy Eyeballs multi-address racing,
//! incoming confirmation-based pairing with 8-char SAS, and DHCP IP auto-update.

#![allow(clippy::unwrap_used)]

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use bridge_core::PairingSecret;
use bridge_daemon::{NodeEvent, derive_pairing_sas};
use bridge_discovery::MemoryBus;
use bridge_testkit::{Network, mutually_trusting, strangers};
use bridge_transport::{ExpectedPeer, TrustPolicy};

const WAIT: Duration = Duration::from_secs(10);

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn happy_eyeballs_pairs_and_dials_when_first_address_is_dead() {
    let net = Network::new(201);
    let mut specs = strangers(&net, 2).unwrap().into_iter();
    let a = specs.next().unwrap().start("laptop", |b| b);
    let b = specs.next().unwrap().start("desktop", |b| b);

    let invite = b.handle.open_pairing().await.unwrap();
    let secret = PairingSecret::from_code(&invite.code).unwrap();
    // Unreachable IP in the simulated network (nobody listens here) listed first!
    let dead_first: SocketAddr = "192.168.250.250:47800".parse().unwrap();

    let started = Instant::now();
    let paired = a
        .handle
        .pair_addrs(&[dead_first, b.addr], ExpectedPeer::Device(b.id), secret)
        .await
        .unwrap();
    assert_eq!(paired, b.id);
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "Happy Eyeballs must connect via live second address without waiting for dead first address timeout"
    );
    assert!(a.handle.wait_connected(b.id, true, WAIT).await);
    assert!(b.handle.wait_connected(a.id, true, WAIT).await);

    // Also verify dial_addrs with dead first address + live second address connects quickly.
    let net2 = Network::new(202);
    let mut specs2 = mutually_trusting(&net2, 2).unwrap().into_iter();
    let c = specs2.next().unwrap().start("c", |b| b);
    let d = specs2.next().unwrap().start("d", |b| b);
    let started_dial = Instant::now();
    c.handle.dial_addrs(vec![dead_first, d.addr], d.id);
    assert!(c.handle.wait_connected(d.id, true, WAIT).await);
    assert!(
        started_dial.elapsed() < Duration::from_secs(4),
        "dial_loop Happy Eyeballs must fail over quickly to second address"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn incoming_pairing_confirmation_accept_and_decline_with_sas() {
    // 1. Accept flow.
    let net = Network::new(203);
    let mut specs = strangers(&net, 2).unwrap().into_iter();
    let a = specs.next().unwrap().start("initiator-pc", |b| b);
    let b = specs.next().unwrap().start("responder-pc", |b| b);

    let _invite = b.handle.open_pairing().await.unwrap();
    let mut b_events = b.handle.subscribe();

    let a_handle = a.handle.clone();
    let b_addr = b.addr;
    let b_id = b.id;
    let pair_task = tokio::spawn(async move {
        a_handle
            .request_pairing(&[b_addr], ExpectedPeer::Device(b_id))
            .await
    });

    let incoming = tokio::time::timeout(WAIT, async {
        loop {
            if let Ok(NodeEvent::IncomingPairingRequest(req)) = b_events.recv().await {
                return req;
            }
        }
    })
    .await
    .expect("responder receives IncomingPairingRequest event");

    assert_eq!(incoming.device, a.id);
    assert_eq!(incoming.name, "initiator-pc");
    assert_eq!(incoming.fingerprint, a.id.fingerprint());
    assert_eq!(incoming.sas.len(), 8);
    assert_eq!(
        incoming.sas,
        derive_pairing_sas(a.id, b.id),
        "SAS must be symmetric between both peers"
    );
    assert_eq!(
        derive_pairing_sas(a.id, b.id),
        derive_pairing_sas(b.id, a.id)
    );

    let pending = b.handle.pending_pairing_requests();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].device, a.id);

    b.handle.accept_pairing(&a.id.fingerprint()).unwrap();

    let paired_id = tokio::time::timeout(WAIT, pair_task)
        .await
        .expect("pair task finished")
        .expect("join")
        .expect("pairing accepted");
    assert_eq!(paired_id, b.id);
    assert!(a.handle.wait_connected(b.id, true, WAIT).await);
    assert!(b.handle.wait_connected(a.id, true, WAIT).await);
    assert!(a.handle.trust().get(&b.id).is_some());
    assert!(b.handle.trust().get(&a.id).is_some());
    assert!(
        !b.handle.trust().pairing_open(),
        "pairing window closes after approval"
    );

    // 2. Decline flow.
    let net2 = Network::new(204);
    let mut specs2 = strangers(&net2, 2).unwrap().into_iter();
    let c = specs2.next().unwrap().start("guest-laptop", |b| b);
    let d = specs2.next().unwrap().start("host-pc", |b| b);
    let _ = d.handle.open_pairing().await.unwrap();
    let mut d_events = d.handle.subscribe();

    let c_handle = c.handle.clone();
    let d_addr = d.addr;
    let d_id = d.id;
    let decline_task = tokio::spawn(async move {
        c_handle
            .request_pairing(&[d_addr], ExpectedPeer::Device(d_id))
            .await
    });

    let req2 = tokio::time::timeout(WAIT, async {
        loop {
            if let Ok(NodeEvent::IncomingPairingRequest(req)) = d_events.recv().await {
                return req;
            }
        }
    })
    .await
    .expect("host receives request");
    assert_eq!(req2.device, c.id);

    d.handle.decline_pairing(&c.id.fingerprint()).unwrap();
    let err = tokio::time::timeout(WAIT, decline_task)
        .await
        .expect("task finished")
        .expect("join")
        .unwrap_err();
    assert!(
        err.to_string().to_lowercase().contains("declined"),
        "unexpected error: {err}"
    );
    assert!(c.handle.trust().get(&d.id).is_none());
    assert!(d.handle.trust().get(&c.id).is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn discovery_auto_updates_dhcp_ip_in_trust_store_and_reconnects() {
    let net = Network::new(205);
    let bus = MemoryBus::new();
    let mut specs = mutually_trusting(&net, 2).unwrap().into_iter();
    let s0 = specs.next().unwrap();
    let s1 = specs.next().unwrap();

    let (id0, addr0) = (s0.identity.id(), s0.socket.addr());
    let (id1, addr1) = (s1.identity.id(), s1.socket.addr());

    // Pre-seed s0's trust store with an outdated/stale DHCP IP for s1.
    let stale_ip: SocketAddr = "192.168.199.199:47800".parse().unwrap();
    s0.trust.update(&id1, |p| p.addrs = vec![stale_ip]);

    // Start n0 first; it tries to dial the stale IP and cannot reach s1 yet.
    let n0 = s0.start("n0", |b| b.discovery(bus.endpoint(id0, addr0)));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!n0.handle.is_connected(&id1));

    // Now s1 announces its new DHCP address `addr1` on discovery.
    let n1 = s1.start("n1", |b| b.discovery(bus.endpoint(id1, addr1)));

    assert!(
        n0.handle.wait_connected(id1, true, WAIT).await,
        "n0 must auto-update dialer from discovery and connect to new DHCP IP"
    );
    assert!(n1.handle.wait_connected(id0, true, WAIT).await);

    let updated = n0.handle.trust().get(&id1).expect("trusted peer");
    assert_eq!(
        updated.addrs.first().copied(),
        Some(addr1),
        "trust store must auto-update primary address to new discovered DHCP IP"
    );
}
