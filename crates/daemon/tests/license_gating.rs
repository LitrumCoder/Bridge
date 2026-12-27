#![allow(clippy::unwrap_used)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bridge_daemon::{
    FREE_DEVICE_LIMIT_MSG, LicenseStore, NodeBuilder, Services, TrustStore, TrustedPeer,
    bind_transport, ipc_handler, unix_now,
};
use bridge_ipc::{Request, Response};
use bridge_license::{
    LicensePayload, LicensePlan, SCHEMA_VERSION, TRIAL_DURATION_SECS, public_key_from_pkcs8,
    sign_payload_pkcs8,
};
use bridge_transport::DeviceIdentity;
use ring::rand::SystemRandom;
use ring::signature::Ed25519KeyPair;
use tokio::sync::Notify;

fn test_keypair() -> (Vec<u8>, [u8; 32]) {
    let rng = SystemRandom::new();
    let doc = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
    let der = doc.as_ref().to_vec();
    let pk = public_key_from_pkcs8(&der).unwrap();
    (der, pk)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn free_tier_allows_two_peers_softly_gates_third_and_pro_unlocks_it() {
    let (pkcs8, pubkey) = test_keypair();
    let now = unix_now();
    // Simulate an expired 14-day trial -> Free tier (max 2 simultaneous peers).
    let hub_license =
        LicenseStore::in_memory_with(now.saturating_sub(TRIAL_DURATION_SECS + 3600), None, pubkey);
    assert_eq!(hub_license.status().tier, "free");
    assert_eq!(hub_license.status().max_devices, 2);

    let id_hub = DeviceIdentity::generate().unwrap();
    let id_p1 = DeviceIdentity::generate().unwrap();
    let id_p2 = DeviceIdentity::generate().unwrap();
    let id_p3 = DeviceIdentity::generate().unwrap();

    let hub_trust = TrustStore::new([
        TrustedPeer::own_device(id_p1.id()),
        TrustedPeer::own_device(id_p2.id()),
        TrustedPeer::own_device(id_p3.id()),
    ]);
    let p1_trust = TrustStore::new([TrustedPeer::own_device(id_hub.id())]);
    let p2_trust = TrustStore::new([TrustedPeer::own_device(id_hub.id())]);
    let p3_trust = TrustStore::new([TrustedPeer::own_device(id_hub.id())]);

    let bind_addr: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let hub = NodeBuilder::new("Hub", hub_trust.clone())
        .license(hub_license.clone())
        .start(bind_transport(bind_addr, id_hub, hub_trust).unwrap())
        .unwrap();
    let p1 = NodeBuilder::new("Peer-1", p1_trust.clone())
        .start(bind_transport(bind_addr, id_p1, p1_trust).unwrap())
        .unwrap();
    let p2 = NodeBuilder::new("Peer-2", p2_trust.clone())
        .start(bind_transport(bind_addr, id_p2, p2_trust).unwrap())
        .unwrap();
    let p3 = NodeBuilder::new("Peer-3", p3_trust.clone())
        .start(bind_transport(bind_addr, id_p3, p3_trust).unwrap())
        .unwrap();

    let hub_addr = hub.listen_addr();
    let p1_id = p1.device_id();
    let p2_id = p2.device_id();
    let p3_id = p3.device_id();

    // 1. First two peers connect cleanly on Free tier.
    p1.dial(hub_addr, hub.device_id());
    p2.dial(hub_addr, hub.device_id());
    assert!(
        hub.wait_connected(p1_id, true, Duration::from_secs(5))
            .await
    );
    assert!(
        hub.wait_connected(p2_id, true, Duration::from_secs(5))
            .await
    );
    assert_eq!(hub.connected_count(), 2);

    // 2. IPC Request::Connect for 3rd peer returns clear Free-tier upgrade message.
    let handler = ipc_handler(hub.clone(), Arc::new(Notify::new()), Services::default());
    let connect_reply = handler(Request::Connect {
        addr: p3.listen_addr(),
        device: p3_id,
    })
    .await;
    assert_eq!(
        connect_reply,
        Response::Error(FREE_DEVICE_LIMIT_MSG.to_owned())
    );

    // 3. Incoming connection from 3rd peer is softly rejected while first 2 stay connected.
    p3.dial(hub_addr, hub.device_id());
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(hub.is_connected(&p1_id), "peer 1 must remain connected");
    assert!(hub.is_connected(&p2_id), "peer 2 must remain connected");
    assert!(
        !hub.is_connected(&p3_id),
        "3rd simultaneous peer must be gated on Free tier"
    );

    // 4. IPC GetLicense -> ActivateLicense (Pro) -> 3rd peer connects!
    let Response::License(before) = handler(Request::GetLicense).await else {
        panic!("expected Response::License");
    };
    assert_eq!(before.tier, "free");
    assert!(!before.active);

    let payload = LicensePayload {
        v: SCHEMA_VERSION,
        plan: LicensePlan::Pro,
        holder: "Pro User".into(),
        license_id: "lic_gate_test".into(),
        issued_at: now.saturating_sub(60),
        expires_at: None,
        max_devices: 0,
    };
    let token = sign_payload_pkcs8(&payload, &pkcs8).unwrap();
    let Response::License(after) = handler(Request::ActivateLicense { key: token }).await else {
        panic!("expected Response::License after activation");
    };
    assert_eq!(after.tier, "pro");
    assert!(after.active);
    assert_eq!(after.max_devices, 0);
    assert!(after.fleet_control_enabled);

    // Trigger dial (or wait for p3's retry) and verify all 3 peers are now connected.
    hub.dial(p3.listen_addr(), p3_id);
    assert!(
        hub.wait_connected(p3_id, true, Duration::from_secs(5))
            .await
    );
    assert_eq!(hub.connected_count(), 3);

    // Clear license reverts cleanly to Free without crashing active sessions.
    let Response::License(cleared) = handler(Request::ClearLicense).await else {
        panic!("expected Response::License after clear");
    };
    assert_eq!(cleared.tier, "free");
    assert!(!cleared.active);

    p3.shutdown().await;
    p2.shutdown().await;
    p1.shutdown().await;
    hub.shutdown().await;
}
