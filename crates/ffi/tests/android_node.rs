#![allow(clippy::unwrap_used)]

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bridge_core::state::StateCommand;
use bridge_daemon::{NodeBuilder, TrustStore, bind_transport};
use bridge_feature_clipboard::{ClipboardConfig, ClipboardFeature};
use bridge_feature_files::{FilesConfig, FilesFeature, TransferState};
use bridge_feature_input::{InputConfig, InputFeature, Wake};
use bridge_ffi::{
    BridgeEventListener, BridgeNode, FfiConfig, FfiMouseButton, FfiNodeEvent, bridge_version,
    parse_qr_uri,
};
use bridge_platform::ClipFormat;
use bridge_platform::Platform;
use bridge_platform::mock::{Injected, MockCapture, MockClipboard, MockInjector, MockScreens};
use bridge_protocol::FeatureId;
use bridge_protocol::input::{HidUsage, MouseButton};
use bridge_transport::DeviceIdentity;

#[derive(Default)]
struct RecordingListener {
    events: Mutex<Vec<FfiNodeEvent>>,
}

impl RecordingListener {
    fn snapshot(&self) -> Vec<FfiNodeEvent> {
        self.events.lock().unwrap().clone()
    }

    fn wait_until(&self, timeout: Duration, pred: impl Fn(&[FfiNodeEvent]) -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if pred(&self.events.lock().unwrap()) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }
}

impl BridgeEventListener for RecordingListener {
    fn on_event(&self, event: FfiNodeEvent) {
        self.events.lock().unwrap().push(event);
    }
}

#[test]
fn qr_pairing_touchpad_clipboard_files_and_states_with_desktop() {
    assert!(!bridge_version().is_empty());

    let tmp = tempfile::tempdir().unwrap();
    let desk_dir = tmp.path().join("desktop");
    let desk_downloads = desk_dir.join("downloads");
    let android_dir = tmp.path().join("android");
    let android_downloads = android_dir.join("incoming");
    std::fs::create_dir_all(&desk_downloads).unwrap();

    // Start a desktop host node on loopback using a dedicated tokio runtime.
    let desk_rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let desk_injector = Arc::new(MockInjector::default());
    let desk_clip = Arc::new(MockClipboard::default());

    let (desk_node, desk_files) = desk_rt.block_on(async {
        let identity = DeviceIdentity::load_or_create(&desk_dir.join("identity")).unwrap();
        let desk_id = identity.id();
        let trust = TrustStore::open(&desk_dir.join("trust.toml")).unwrap();
        let addr: SocketAddr = "127.0.0.1:0".parse().unwrap();
        let transport = bind_transport(addr, identity, trust.clone()).unwrap();

        let mut builder = NodeBuilder::new("Desktop", trust);
        let (link, incoming) = builder.bulk();
        let (files_feature, files_handle) = FilesFeature::new(
            FilesConfig::new(desk_downloads.clone()),
            link,
            incoming,
            builder.local_sender(FeatureId::FILES).into_post(),
        );
        builder = builder.feature(files_feature).unwrap();

        let clip_feature = ClipboardFeature::new(
            desk_clip.clone(),
            ClipboardConfig::default(),
            builder.local_sender(FeatureId::CLIPBOARD).into_post(),
        )
        .unwrap();
        builder = builder.feature(clip_feature).unwrap();

        let platform = Platform {
            capture: Arc::new(MockCapture::default()),
            injector: desk_injector.clone(),
            screens: Arc::new(MockScreens::single_hd()),
        };
        let wake_sender = builder.local_sender(FeatureId::INPUT);
        let input_feature = InputFeature::new(
            desk_id,
            platform,
            InputConfig::default(),
            Arc::new(move || wake_sender.post(Wake)),
        )
        .unwrap();
        builder = builder.feature(input_feature).unwrap();

        let handle = builder.start(transport).unwrap();
        (handle, files_handle)
    });

    let listener = Arc::new(RecordingListener::default());
    let android = BridgeNode::start(
        FfiConfig {
            name: "Pixel".into(),
            data_dir: android_dir.to_string_lossy().into_owned(),
            incoming_dir: android_downloads.to_string_lossy().into_owned(),
            port: 0,
            hide_name: false,
            confirm_incoming_files: true,
            enable_mdns: false,
        },
        listener.clone(),
    )
    .unwrap();
    android.set_network_fingerprint(Some(b"home-gw".to_vec()));

    // 1. Pair via QR URI.
    let invite = desk_rt.block_on(desk_node.open_pairing()).unwrap();
    let preview = parse_qr_uri(invite.qr_uri.clone()).expect("valid QR URI");
    assert_eq!(preview.device_id, desk_node.device_id().to_base32());
    let paired_desk_id = android.pair_uri(invite.qr_uri).unwrap();
    assert_eq!(paired_desk_id, desk_node.device_id().to_base32());

    assert!(listener.wait_until(Duration::from_secs(5), |evs| {
        evs.iter().any(
            |e| matches!(e, FfiNodeEvent::Paired { device_id, .. } if device_id == &paired_desk_id),
        )
    }));
    assert!(desk_rt.block_on(desk_node.wait_connected(
        bridge_protocol::DeviceId::from_base32(&android.status().device_id).unwrap(),
        true,
        Duration::from_secs(5),
    )));
    assert!(listener.wait_until(Duration::from_secs(5), |_| {
        android
            .devices()
            .iter()
            .any(|p| p.id == paired_desk_id && p.connected)
    }));

    // Wait for the peer's Permissions control frame to grant input before asserting touchpad actions.
    let perm_start = Instant::now();
    loop {
        android.touchpad_move(paired_desk_id.clone(), 1, 0).unwrap();
        if desk_injector
            .log()
            .contains(&Injected::MoveRel { dx: 1, dy: 0 })
        {
            desk_injector.clear();
            break;
        }
        assert!(
            perm_start.elapsed() < Duration::from_secs(5),
            "peer permissions never enabled touchpad input"
        );
        std::thread::sleep(Duration::from_millis(25));
    }

    // 2. Relative touchpad + keyboard injection without Enter.
    android
        .touchpad_move(paired_desk_id.clone(), 12, -8)
        .unwrap();
    android
        .touchpad_click(paired_desk_id.clone(), FfiMouseButton::Left)
        .unwrap();
    android
        .touchpad_wheel(paired_desk_id.clone(), 0, -240)
        .unwrap();
    android
        .touchpad_key(paired_desk_id.clone(), HidUsage::A.0, true)
        .unwrap();
    android
        .touchpad_text(paired_desk_id.clone(), "Привет 123\n".into())
        .unwrap();
    android
        .touchpad_release_all(paired_desk_id.clone())
        .unwrap();

    let injected_ok = desk_rt.block_on(desk_injector.wait_for(Duration::from_secs(5), |log| {
        log.contains(&Injected::MoveRel { dx: 12, dy: -8 })
            && log.contains(&Injected::Button {
                button: MouseButton::Left,
                down: true,
            })
            && log.contains(&Injected::Button {
                button: MouseButton::Left,
                down: false,
            })
            && log.contains(&Injected::Wheel { dx: 0, dy: -240 })
            && log.contains(&Injected::Key {
                usage: HidUsage::A,
                down: true,
            })
            && log.contains(&Injected::Key {
                usage: HidUsage::A,
                down: false,
            })
            && log.contains(&Injected::Text("Привет 123\n".into()))
    }));
    assert!(
        injected_ok,
        "desktop injector log: {:?}",
        desk_injector.log()
    );

    // 3. Bidirectional clipboard sync.
    android.push_clipboard_text("from-phone".into());
    assert!(desk_rt.block_on(desk_clip.wait_announced(Duration::from_secs(5), ClipFormat::TEXT)));
    assert_eq!(
        desk_clip.paste(ClipFormat::TEXT).as_deref(),
        Some("from-phone".as_bytes())
    );

    desk_clip.copy(&[(ClipFormat::TEXT, b"from-desktop")], false);
    assert!(listener.wait_until(Duration::from_secs(5), |evs| {
        evs.iter()
            .any(|e| matches!(e, FfiNodeEvent::ClipboardText { text } if text == "from-desktop"))
    }));

    // 4. File transfer both ways (including incoming confirmation + saved_paths).
    let phone_src = android_dir.join("note.txt");
    std::fs::write(&phone_src, b"hello from android").unwrap();
    let out_id = android
        .send_files(
            paired_desk_id.clone(),
            vec![phone_src.to_string_lossy().into_owned()],
        )
        .unwrap();
    let start = Instant::now();
    let desk_received = loop {
        if let Some(t) = desk_files
            .transfers()
            .into_iter()
            .find(|t| t.state == TransferState::Done)
        {
            break t;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "desktop receive timed out ({out_id})"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(desk_received.state, TransferState::Done);
    assert_eq!(
        std::fs::read(desk_downloads.join("note.txt")).unwrap(),
        b"hello from android"
    );

    let desk_src = desk_dir.join("photo.bin");
    let payload = vec![0x5Au8; 4096];
    std::fs::write(&desk_src, &payload).unwrap();
    let android_peer_id =
        bridge_protocol::DeviceId::from_base32(&android.status().device_id).unwrap();
    let in_tid = desk_rt
        .block_on(desk_files.send(android_peer_id, vec![desk_src]))
        .unwrap();
    let in_tid_str = in_tid.to_string();

    assert!(listener.wait_until(Duration::from_secs(5), |evs| {
        evs.iter()
            .any(|e| matches!(e, FfiNodeEvent::IncomingTransfer { id, .. } if id == &in_tid_str))
    }));
    android.accept_transfer(in_tid_str.clone()).unwrap();
    assert!(listener.wait_until(Duration::from_secs(10), |evs| {
        evs.iter().any(|e| {
            matches!(
                e,
                FfiNodeEvent::TransferUpdated { transfer }
                    if transfer.id == in_tid_str && transfer.state == "done" && !transfer.saved_paths.is_empty()
            )
        })
    }));
    let completed = android
        .transfers()
        .into_iter()
        .find(|t| t.id == in_tid_str)
        .unwrap();
    assert_eq!(completed.state, "done");
    assert_eq!(completed.saved_paths.len(), 1);
    assert_eq!(std::fs::read(&completed.saved_paths[0]).unwrap(), payload);

    // 5. Device states, network profiles, permissions, and unpair.
    let net_start = Instant::now();
    loop {
        match android.save_profile("Home".into(), true) {
            Ok(()) => break,
            Err(_) if net_start.elapsed() < Duration::from_secs(4) => {
                std::thread::sleep(Duration::from_millis(150));
            }
            Err(e) => panic!("save_profile failed: {e}"),
        }
    }
    assert!(
        android
            .profiles()
            .iter()
            .any(|p| p.name == "Home" && p.auto_join)
    );

    android.set_state("pause".into()).unwrap();
    assert!(listener.wait_until(Duration::from_secs(5), |evs| {
        evs.iter()
            .any(|e| matches!(e, FfiNodeEvent::StateChanged { state } if state == "paused"))
    }));
    android.set_state("resume".into()).unwrap();
    assert!(listener.wait_until(Duration::from_secs(5), |evs| {
        evs.iter()
            .any(|e| matches!(e, FfiNodeEvent::StateChanged { state } if state == "connected"))
    }));

    android
        .set_permissions(paired_desk_id.clone(), vec![1, 2])
        .unwrap();
    assert_eq!(android.devices()[0].granted, vec![1, 2]);

    assert!(android.forget_profile("Home".into()));
    android.unpair(paired_desk_id.clone()).unwrap();
    assert!(android.devices().is_empty());

    // Keep desktop state machine exercised cleanly as well.
    desk_node.set_state(StateCommand::Leave);
    android.shutdown();
    desk_rt.block_on(desk_node.shutdown());
    let _ = listener.snapshot();
}

#[test]
fn two_ffi_nodes_pair_and_exchange_clipboard_and_files() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let events_a = Arc::new(RecordingListener::default());
    let events_b = Arc::new(RecordingListener::default());

    let node_a = BridgeNode::start(
        FfiConfig {
            name: "Phone-A".into(),
            data_dir: root.join("a-data").to_string_lossy().into_owned(),
            incoming_dir: root.join("a-in").to_string_lossy().into_owned(),
            port: 0,
            hide_name: false,
            confirm_incoming_files: false,
            enable_mdns: false,
        },
        events_a.clone(),
    )
    .unwrap();
    let node_b = BridgeNode::start(
        FfiConfig {
            name: "Node-B".into(),
            data_dir: root.join("b-data").to_string_lossy().into_owned(),
            incoming_dir: root.join("b-in").to_string_lossy().into_owned(),
            port: 0,
            hide_name: false,
            confirm_incoming_files: false,
            enable_mdns: false,
        },
        events_b.clone(),
    )
    .unwrap();

    let invite = node_b.open_pairing().unwrap();
    assert!(parse_qr_uri(invite.qr_uri).is_some());
    let port_b = node_b
        .status()
        .listen_addr
        .rsplit(':')
        .next()
        .unwrap()
        .to_owned();
    let paired_id = node_a
        .pair_code(format!("127.0.0.1:{port_b}"), invite.code)
        .unwrap();
    assert_eq!(paired_id, node_b.status().device_id);

    assert!(events_a.wait_until(Duration::from_secs(5), |_| {
        node_a
            .devices()
            .iter()
            .any(|p| p.id == paired_id && p.connected)
            && node_b.devices().iter().any(|p| p.connected)
    }));

    node_a.push_clipboard_text("hello-from-android-ffi".into());
    assert!(events_b.wait_until(Duration::from_secs(5), |evs| {
        evs.iter()
            .any(|e| matches!(e, FfiNodeEvent::ClipboardText { text } if text == "hello-from-android-ffi"))
    }));

    let payload = b"Bridge FFI file transfer OK";
    let src_file = root.join("sample.txt");
    std::fs::write(&src_file, payload).unwrap();
    let tid = node_a
        .send_files(paired_id, vec![src_file.to_string_lossy().into_owned()])
        .unwrap();

    assert!(
        events_b.wait_until(Duration::from_secs(10), |evs| {
            evs.iter().any(|e| {
                matches!(
                    e,
                    FfiNodeEvent::TransferUpdated { transfer }
                        if transfer.id == tid && transfer.state == "done" && !transfer.saved_paths.is_empty()
                )
            })
        }),
        "node_a transfers={:?}, node_b transfers={:?}, events_b={:?}",
        node_a.transfers(),
        node_b.transfers(),
        events_b.snapshot()
    );

    let saved = events_b
        .snapshot()
        .into_iter()
        .find_map(|e| match e {
            FfiNodeEvent::TransferUpdated { transfer }
                if transfer.id == tid && transfer.state == "done" =>
            {
                transfer.saved_paths.into_iter().next()
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(std::fs::read(&saved).unwrap(), payload);

    node_a.shutdown();
    node_b.shutdown();
}

#[test]
fn ffi_node_exposes_license_trial_activate_and_clear() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let events = Arc::new(RecordingListener::default());

    let node = BridgeNode::start(
        FfiConfig {
            name: "Phone-Lic".into(),
            data_dir: root.join("data").to_string_lossy().into_owned(),
            incoming_dir: root.join("in").to_string_lossy().into_owned(),
            port: 0,
            hide_name: false,
            confirm_incoming_files: false,
            enable_mdns: false,
        },
        events,
    )
    .unwrap();

    let status = node.license_status();
    assert_eq!(status.tier, "trial");
    assert!(status.active);
    assert_eq!(status.trial_days_left, 14);
    assert_eq!(status.max_devices, 0);
    assert!(status.fleet_control_enabled);
    assert!(status.advanced_midi_enabled);
    assert!(!status.expired);

    assert!(node.activate_license("BRIDGE-PRO-bad.key".into()).is_err());

    let cleared = node.clear_license();
    assert_eq!(cleared.tier, "trial");
    assert!(cleared.active);

    node.shutdown();
}
