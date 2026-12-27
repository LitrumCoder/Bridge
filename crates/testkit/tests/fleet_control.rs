//! Integration tests for Fleet Control, Wake-on-LAN, trust MAC auto-persistence,
//! and opt-in shared clipboard history across two full nodes.

#![allow(clippy::unwrap_used)]

use std::net::UdpSocket;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bridge_daemon::{ClipboardHistory, Services, TrustStore, TrustedPeer, ipc_handler, wol};
use bridge_feature_clipboard::{ClipboardConfig, ClipboardFeature, ClipboardHandle};
use bridge_feature_control::{ControlConfig, ControlEvent, ControlFeature, ControlHandle};
use bridge_ipc::{
    ControlCommandDto, DaemonSettings, MediaActionDto, PeerTelemetry, Request, Response, UiEvent,
};
use bridge_platform::ClipFormat;
use bridge_platform::mock::{MockControlAction, MockPlatform};
use bridge_protocol::fleet::{ControlCommand, MediaAction};
use bridge_protocol::{BoundedString, DeviceId, FeatureId, PermissionId};
use bridge_testkit::{Network, NodeSpec, TestNode, mutually_trusting};
use bridge_transport::DeviceIdentity;
use tokio::sync::Notify;

const WAIT: Duration = Duration::from_secs(10);

struct ControlNode {
    node: TestNode,
    control: ControlHandle,
    clipboard: ClipboardHandle,
    history: ClipboardHistory,
    events: Arc<Mutex<Vec<ControlEvent>>>,
    services: Services,
}

fn start_fleet_node(
    spec: NodeSpec,
    name: &str,
    mock: &MockPlatform,
    history_enabled: bool,
) -> ControlNode {
    let trust = spec.trust.clone();
    let ctrl_mock = mock.device_control.clone();
    let clip_mock = mock.clipboard.clone();
    let history = ClipboardHistory::new(history_enabled);
    let events = Arc::new(Mutex::new(Vec::new()));
    let (ctrl_ev_tx, mut ctrl_ev_rx) = tokio::sync::mpsc::unbounded_channel();

    let mut ctrl_handle_slot = None;
    let mut clip_handle_slot = None;
    let local_name = name.to_owned();
    let history_obs = history.clone();
    let trust_obs = trust.clone();

    let node = spec.start(name, |b| {
        let post_ctrl = b.local_sender(FeatureId::CONTROL).into_post();
        let cfg = ControlConfig {
            app_version: "0.2.0".into(),
            poll_interval: Duration::from_millis(50),
            broadcast_interval: Duration::from_secs(5),
            command_timeout: Duration::from_secs(5),
        };
        let (mut ctrl_feat, ctrl_handle) = ControlFeature::new(ctrl_mock, cfg, post_ctrl);
        let ev_log = events.clone();
        ctrl_feat = ctrl_feat.on_event(Arc::new(move |ev| {
            ev_log.lock().unwrap().push(ev.clone());
            let _ = ctrl_ev_tx.send(ev);
        }));
        ctrl_handle_slot = Some(ctrl_handle);

        let post_clip = b.local_sender(FeatureId::CLIPBOARD).into_post();
        let clip_feat = ClipboardFeature::new(clip_mock, ClipboardConfig::default(), post_clip)
            .unwrap()
            .with_text_observer(Arc::new(move |source, text, concealed| {
                let source_name = match source {
                    None => local_name.clone(),
                    Some(peer) => trust_obs
                        .get(&peer)
                        .and_then(|p| p.name)
                        .unwrap_or_else(|| peer.fingerprint()),
                };
                history_obs.record(&text, concealed, source, source_name);
            }));
        clip_handle_slot = Some(clip_feat.handle());

        b.feature(ctrl_feat).unwrap().feature(clip_feat).unwrap()
    });

    let control = ctrl_handle_slot.unwrap();
    let clipboard = clip_handle_slot.unwrap();
    let services = Services {
        control: Some(control.clone()),
        clipboard: Some(clipboard.clone()),
        clipboard_history: history.clone(),
        ..Services::default()
    };
    services.settings.lock().unwrap().clipboard_history_enabled = history_enabled;

    let node_bg = node.handle.clone();
    let trust_bg = trust;
    let ui_bg = services.events.clone();
    tokio::spawn(async move {
        while let Some(ev) = ctrl_ev_rx.recv().await {
            match ev {
                ControlEvent::TelemetryUpdated {
                    peer,
                    telemetry,
                    updated_at_ms,
                } => {
                    if !telemetry.lan_macs.is_empty() {
                        trust_bg.note_lan_macs(&peer, &telemetry.lan_macs);
                    }
                    let dto = PeerTelemetry::from_wire(&telemetry, updated_at_ms);
                    node_bg.set_peer_telemetry(peer, Some(dto.clone()));
                    ui_bg.push(UiEvent::TelemetryUpdated {
                        device: peer,
                        telemetry: dto,
                    });
                }
                ControlEvent::TelemetryCleared { peer } => {
                    node_bg.set_peer_telemetry(peer, None);
                }
                ControlEvent::Pinged { peer } => {
                    ui_bg.push(UiEvent::PeerPinged { device: peer });
                }
                ControlEvent::StateRequested { .. } => {}
            }
        }
    });

    ControlNode {
        node,
        control,
        clipboard,
        history,
        events,
        services,
    }
}

async fn wait_telemetry<F: Fn(&PeerTelemetry) -> bool>(
    node: &TestNode,
    peer: DeviceId,
    pred: F,
) -> PeerTelemetry {
    tokio::time::timeout(WAIT, async {
        loop {
            if let Some(p) = node
                .handle
                .status()
                .peers
                .into_iter()
                .find(|p| p.id == peer)
                && let Some(t) = p.telemetry
                && pred(&t)
            {
                return t;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("timed out waiting for peer telemetry")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn telemetry_commands_permissions_and_invalid_urls_end_to_end() {
    let net = Network::new(701);
    let (ma, mb) = (MockPlatform::new(), MockPlatform::new());
    mb.device_control.update_telemetry(|t| {
        t.battery_percent = Some(91);
        t.battery_charging = true;
        t.volume = Some(40);
        t.muted = false;
    });

    let mut specs = mutually_trusting(&net, 2).unwrap().into_iter();
    let a = start_fleet_node(specs.next().unwrap(), "desk", &ma, false);
    let b = start_fleet_node(specs.next().unwrap(), "laptop", &mb, false);

    a.node.handle.dial(b.node.addr, b.node.id);
    assert!(a.node.handle.wait_connected(b.node.id, true, WAIT).await);
    assert!(b.node.handle.wait_connected(a.node.id, true, WAIT).await);

    // 1. Initial telemetry arrives and populates PeerStatus.telemetry.
    let t = wait_telemetry(&a.node, b.node.id, |t| t.battery_percent == Some(91)).await;
    assert!(t.battery_charging);
    assert_eq!(t.volume, Some(40));

    // 2. Significant change on B broadcasts immediately.
    mb.device_control.update_telemetry(|t| {
        t.battery_percent = Some(55);
        t.battery_charging = false;
        t.muted = true;
    });
    b.control.refresh_telemetry();
    let t2 = wait_telemetry(&a.node, b.node.id, |t| {
        t.battery_percent == Some(55) && t.muted
    })
    .await;
    assert!(!t2.battery_charging);

    // 3. Valid remote control commands execute on B and return ControlResult { ok: true }.
    let r_vol = a
        .control
        .send_command(b.node.id, ControlCommand::SetVolume(72))
        .await
        .unwrap();
    assert!(r_vol.ok);

    let r_media = a
        .control
        .send_command(b.node.id, ControlCommand::Media(MediaAction::Next))
        .await
        .unwrap();
    assert!(r_media.ok);
    assert_ne!(r_vol.req_id, r_media.req_id);

    let r_ping = a
        .control
        .send_command(b.node.id, ControlCommand::PingDevice)
        .await
        .unwrap();
    assert!(r_ping.ok);
    assert_eq!(r_ping.message.as_str(), "pong");

    let r_url = a
        .control
        .send_command(
            b.node.id,
            ControlCommand::OpenUrl(BoundedString::truncating("https://example.com/bridge")),
        )
        .await
        .unwrap();
    assert!(r_url.ok);

    let actions = mb.device_control.actions();
    assert!(actions.contains(&MockControlAction::SetVolume(72)));
    assert!(actions.contains(&MockControlAction::Media(MediaAction::Next)));
    assert!(actions.contains(&MockControlAction::Ping));
    assert!(actions.contains(&MockControlAction::OpenUrl(
        "https://example.com/bridge".into()
    )));
    assert!(
        b.events
            .lock()
            .unwrap()
            .contains(&ControlEvent::Pinged { peer: a.node.id })
    );

    // 4. Invalid OpenUrl commands (javascript:, file://) are strictly blocked.
    let handler = ipc_handler(
        a.node.handle.clone(),
        Arc::new(Notify::new()),
        a.services.clone(),
    );
    for bad_url in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "https://example.com/bad\nline",
        "http://",
    ] {
        let resp = handler(Request::SendControl {
            device: b.node.id.to_base32(),
            command: ControlCommandDto::OpenUrl(bad_url.into()),
        })
        .await;
        assert!(
            matches!(resp, Response::Error(_)),
            "expected rejection for {bad_url}, got {resp:?}"
        );
    }

    // Also test valid IPC SendControl roundtrip.
    let ok_ipc = handler(Request::SendControl {
        device: b.node.id.to_base32(),
        command: ControlCommandDto::Media(MediaActionDto::PlayPause),
    })
    .await;
    assert!(matches!(ok_ipc, Response::ControlResult(r) if r.ok));

    // 5. Revoking PermissionId::CONTROL on B rejects commands with "permission denied"
    // while still accepting A's telemetry.
    assert!(b.node.handle.set_permissions(
        a.node.id,
        vec![PermissionId::INPUT, PermissionId::CLIPBOARD]
    ));
    tokio::time::sleep(Duration::from_millis(100)).await;
    mb.device_control.clear_actions();

    let denied = a
        .control
        .send_command(b.node.id, ControlCommand::SetVolume(15))
        .await
        .unwrap();
    assert!(!denied.ok);
    assert_eq!(denied.message.as_str(), "permission denied");
    assert!(mb.device_control.actions().is_empty());

    // Telemetry from A still arrives on B without PermissionId::CONTROL.
    ma.device_control
        .update_telemetry(|t| t.battery_percent = Some(29));
    a.control.refresh_telemetry();
    let on_b = wait_telemetry(&b.node, a.node.id, |t| t.battery_percent == Some(29)).await;
    assert_eq!(on_b.battery_percent, Some(29));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn telemetry_lan_macs_persist_in_trust_toml_and_wol_packet_sends() {
    let dir = std::env::temp_dir().join(format!("bridge-fleet-wol-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let trust_path_a = dir.join("trust_a.toml");

    let net = Network::new(702);
    let id_a = DeviceIdentity::generate().unwrap();
    let id_b = DeviceIdentity::generate().unwrap();
    let dev_a = id_a.id();
    let dev_b = id_b.id();

    let trust_a = TrustStore::open(&trust_path_a).unwrap();
    trust_a.insert(TrustedPeer::own_device(dev_b));
    let trust_b = TrustStore::new([TrustedPeer::own_device(dev_a)]);

    let spec_a = NodeSpec {
        identity: id_a,
        trust: trust_a.clone(),
        socket: net.socket(),
    };
    let spec_b = NodeSpec {
        identity: id_b,
        trust: trust_b,
        socket: net.socket(),
    };

    let (ma, mb) = (MockPlatform::new(), MockPlatform::new());
    let mac = [0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0x42];
    mb.device_control.update_telemetry(|t| {
        t.lan_macs = vec![mac];
    });

    let a = start_fleet_node(spec_a, "desk", &ma, false);
    let b = start_fleet_node(spec_b, "workstation", &mb, false);

    a.node.handle.dial(b.node.addr, b.node.id);
    assert!(a.node.handle.wait_connected(b.node.id, true, WAIT).await);
    assert!(b.node.handle.wait_connected(a.node.id, true, WAIT).await);

    // Wait for B's telemetry carrying lan_macs to arrive and save to trust.toml.
    let tele = wait_telemetry(&a.node, dev_b, |t| !t.lan_macs.is_empty()).await;
    assert_eq!(tele.lan_macs, vec!["aa:bb:cc:dd:ee:42".to_owned()]);

    // Reload trust.toml from disk to verify persistence.
    let reloaded = TrustStore::open(&trust_path_a).unwrap();
    let saved_peer = reloaded.get(&dev_b).unwrap();
    assert!(
        saved_peer
            .mac_addrs
            .contains(&"aa:bb:cc:dd:ee:42".to_owned())
    );

    // Request::Devices exposes mac_addrs for offline Wake-on-LAN UI.
    let handler = ipc_handler(
        a.node.handle.clone(),
        Arc::new(Notify::new()),
        a.services.clone(),
    );
    let Response::Devices(devices) = handler(Request::Devices).await else {
        panic!("expected Devices response");
    };
    let dev_entry = devices.iter().find(|d| d.id == dev_b).unwrap();
    assert!(
        dev_entry
            .mac_addrs
            .contains(&"aa:bb:cc:dd:ee:42".to_owned())
    );

    // Verify Wake-on-LAN magic packet over real loopback UDP using the saved MAC.
    let parsed = wol::parse_mac(&dev_entry.mac_addrs[0]).unwrap();
    assert_eq!(parsed, mac);
    let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
    rx.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let sent = wol::send_magic_packet_to(parsed, &[rx.local_addr().unwrap()]).unwrap();
    assert_eq!(sent, 1);
    let mut buf = [0u8; 128];
    let (n, _) = rx.recv_from(&mut buf).unwrap();
    assert_eq!(n, 102);
    assert_eq!(&buf[..6], &[0xFF; 6]);
    for i in 0..16 {
        assert_eq!(&buf[6 + i * 6..6 + (i + 1) * 6], &mac);
    }

    // IPC WakePeer succeeds when MAC is known (uses OS broadcast socket).
    let wake_resp = handler(Request::WakePeer {
        device: dev_b.to_base32(),
    })
    .await;
    assert_eq!(wake_resp, Response::Ok);

    // Shutdown cleanly and verify unknown/no-MAC peer fails WakePeer cleanly.
    let ghost = DeviceId([0xee; 32]);
    trust_a.insert(TrustedPeer::own_device(ghost));
    let no_mac_resp = handler(Request::WakePeer {
        device: ghost.to_base32(),
    })
    .await;
    assert!(matches!(no_mac_resp, Response::Error(_)));

    a.node.handle.shutdown().await;
    b.node.handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn clipboard_history_opt_in_excludes_concealed_and_replays_across_nodes() {
    let net = Network::new(703);
    let (ma, mb) = (MockPlatform::new(), MockPlatform::new());
    let mut specs = mutually_trusting(&net, 2).unwrap().into_iter();
    let a = start_fleet_node(specs.next().unwrap(), "desk", &ma, false);
    let b = start_fleet_node(specs.next().unwrap(), "laptop", &mb, true);

    a.node.handle.dial(b.node.addr, b.node.id);
    assert!(a.node.handle.wait_connected(b.node.id, true, WAIT).await);
    assert!(b.node.handle.wait_connected(a.node.id, true, WAIT).await);

    let handler_a = ipc_handler(
        a.node.handle.clone(),
        Arc::new(Notify::new()),
        a.services.clone(),
    );

    // History is disabled by default on A (opt-in): copies are NOT stored on A.
    ma.clipboard
        .copy(&[(ClipFormat::TEXT, b"before-opt-in")], false);
    assert!(mb.clipboard.wait_announced(WAIT, ClipFormat::TEXT).await);
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(a.history.entries().is_empty());

    // Enable clipboard history via IPC UpdateSettings on A.
    let mut next_settings = DaemonSettings {
        clipboard_history_enabled: true,
        ..DaemonSettings::default()
    };
    next_settings.download_dir = std::env::temp_dir().to_string_lossy().into_owned();
    assert_eq!(
        handler_a(Request::UpdateSettings(next_settings)).await,
        Response::Ok
    );

    // Copy normal text on A -> recorded in A's history and received on B.
    ma.clipboard
        .copy(&[(ClipFormat::TEXT, b"hello-fleet")], false);
    tokio::time::sleep(Duration::from_millis(120)).await;

    // Copy concealed password on A -> strictly excluded from history AND not shared to B.
    let before_b_count = mb.clipboard.announce_count();
    ma.clipboard
        .copy(&[(ClipFormat::TEXT, b"super-secret-password")], true);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(mb.clipboard.announce_count(), before_b_count);

    // Copy on B -> arrives on A and recorded in A's history.
    mb.clipboard
        .copy(&[(ClipFormat::TEXT, b"from-laptop")], false);
    assert!(ma.clipboard.wait_announced(WAIT, ClipFormat::TEXT).await);
    tokio::time::sleep(Duration::from_millis(120)).await;

    let Response::ClipboardHistory(entries) = handler_a(Request::ClipboardHistory).await else {
        panic!("expected ClipboardHistory response");
    };
    let texts: Vec<&str> = entries.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(texts, vec!["from-laptop", "hello-fleet"]);
    assert!(!texts.contains(&"super-secret-password"));
    assert!(!texts.contains(&"before-opt-in"));

    // Replay "hello-fleet" via IPC -> pushes back to B's clipboard.
    let replay_id = entries.iter().find(|e| e.text == "hello-fleet").unwrap().id;
    let before_replay = mb.clipboard.announce_count();
    assert_eq!(
        handler_a(Request::ReplayClipboardHistory { id: replay_id }).await,
        Response::Ok
    );
    let replayed = tokio::time::timeout(WAIT, async {
        loop {
            if mb.clipboard.announce_count() > before_replay {
                let c = mb.clipboard.clone();
                if let Some(bytes) = tokio::task::spawn_blocking(move || c.paste(ClipFormat::TEXT))
                    .await
                    .unwrap()
                {
                    return bytes;
                }
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("timed out waiting for replayed clipboard");
    assert_eq!(replayed, b"hello-fleet");

    // Clear history via IPC.
    assert_eq!(
        handler_a(Request::ClearClipboardHistory).await,
        Response::Ok
    );
    let Response::ClipboardHistory(after_clear) = handler_a(Request::ClipboardHistory).await else {
        panic!("expected ClipboardHistory response");
    };
    assert!(after_clear.is_empty());

    // Keep unused fields exercised cleanly.
    let _ = (&a.clipboard, &b.clipboard, &b.history);
}
