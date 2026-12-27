//! 3-node v0.2.0 integration stress test over `netsim` / QUIC:
//! - 3 full nodes (alpha, beta, gamma) in a mesh with 5% packet loss
//! - Concurrent workloads:
//!   1. File transfer (8 MiB default for CI, 100 MiB when `BRIDGE_STRESS_100MB=1`)
//!      with mid-transfer disconnect, `on_network_changed` reconnect, BLAKE3 resume,
//!      and byte-for-byte integrity verification;
//!   2. Intensive input stream (cursor motion + key press/release) measuring p50/p99
//!      capture-to-injection latency and asserting 0 stuck keys after disconnect & recovery;
//!   3. Intensive MIDI stream (NoteOn/NoteOff + sustain pedal) asserting 0 stuck notes
//!      on both receiving nodes after disconnect & recovery;
//!   4. Fleet Control commands (`SetVolume`, `Media`, `PingDevice`) across the 3-node mesh
//!      during active transfer and after recovery.

#![allow(clippy::print_stderr)]

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use bridge_core::input::CaptureEvent;
use bridge_core::midi::NoteTracker;
use bridge_discovery::MemoryBus;
use bridge_feature_control::{ControlConfig, ControlFeature, ControlHandle};
use bridge_feature_files::{FilesConfig, FilesFeature, FilesHandle, TransferState};
use bridge_feature_input::{InputConfig, InputFeature, Wake};
use bridge_feature_midi::{MidiConfig, MidiFeature, MidiHandle};
use bridge_platform::ScreenInfo;
use bridge_platform::mock::{Injected, MockControlAction, MockMidi, MockPlatform};
use bridge_protocol::FeatureId;
use bridge_protocol::control::RectMm;
use bridge_protocol::fleet::{ControlCommand, MediaAction};
use bridge_protocol::input::{HidUsage, MouseButton};
use bridge_testkit::{LinkConfig, Network, NodeSpec, TestNode, mutually_trusting};

const WAIT: Duration = Duration::from_secs(30);
const INSTRUMENT: &str = "StudioKeys";
const CHUNK_BYTES: usize = 1024 * 1024;
const LOSS_RATE: f64 = 0.05;

struct StressNode {
    node: TestNode,
    mock: MockPlatform,
    midi: Arc<MockMidi>,
    files: FilesHandle,
    control: ControlHandle,
    _midi_handle: MidiHandle,
    downloads: PathBuf,
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bridge-stress-v02-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

fn start_stress_node(
    spec: NodeSpec,
    name: &str,
    bus: &MemoryBus,
    downloads: PathBuf,
    instrument: Option<&str>,
) -> StressNode {
    let mock = MockPlatform::new();
    let midi = match instrument {
        Some(inst) => Arc::new(MockMidi::with_instrument(inst)),
        None => Arc::new(MockMidi::default()),
    };

    let id = spec.identity.id();
    let addr = spec.socket.addr();
    let platform = mock.platform();
    let screens = mock.screens.screens();
    let ctrl_mock = mock.device_control.clone();
    let midi_clone = midi.clone();
    let discovery = bus.endpoint(id, addr);

    let mut files_slot = None;
    let mut control_slot = None;
    let mut midi_slot = None;

    let mut files_cfg = FilesConfig::new(downloads.clone());
    files_cfg.stall = Duration::from_secs(2);

    let node = spec.start(name, |b| {
        let local_input = b.local_sender(FeatureId::INPUT);
        let input_feat = InputFeature::new(
            id,
            platform,
            InputConfig::default(),
            Arc::new(move || local_input.post(Wake)),
        )
        .expect("input feature");

        let post_files = b.local_sender(FeatureId::FILES).into_post();
        let (bulk_link, bulk_incoming) = b.bulk();
        let (files_feat, files_handle) =
            FilesFeature::new(files_cfg, bulk_link, bulk_incoming, post_files);
        files_slot = Some(files_handle);

        let post_midi = b.local_sender(FeatureId::MIDI).into_post();
        let mut midi_cfg = MidiConfig::new(name);
        midi_cfg.linger = Duration::from_secs(20);
        let (midi_feat, midi_handle) = MidiFeature::new(midi_clone, midi_cfg, post_midi);
        midi_slot = Some(midi_handle);

        let post_ctrl = b.local_sender(FeatureId::CONTROL).into_post();
        let ctrl_cfg = ControlConfig {
            app_version: "0.2.0".into(),
            poll_interval: Duration::from_millis(100),
            broadcast_interval: Duration::from_secs(5),
            command_timeout: Duration::from_secs(10),
        };
        let (ctrl_feat, ctrl_handle) = ControlFeature::new(ctrl_mock, ctrl_cfg, post_ctrl);
        control_slot = Some(ctrl_handle);

        b.discovery(discovery)
            .screens(screens)
            .feature(input_feat)
            .expect("register input")
            .feature(files_feat)
            .expect("register files")
            .feature(midi_feat)
            .expect("register midi")
            .feature(ctrl_feat)
            .expect("register control")
    });

    StressNode {
        node,
        mock,
        midi,
        files: files_slot.expect("files handle"),
        control: control_slot.expect("control handle"),
        _midi_handle: midi_slot.expect("midi handle"),
        downloads,
    }
}

/// Deterministic payload generator (1 MiB blocks salted by block index).
fn fill_pattern_block(buf: &mut [u8], block_idx: u64) {
    let salt = (block_idx.wrapping_mul(73) ^ (block_idx >> 3)) as u8;
    for (i, byte) in buf.iter_mut().enumerate() {
        *byte = (i as u8)
            .wrapping_mul(31)
            .wrapping_add(salt)
            .wrapping_add((i >> 8) as u8);
    }
}

fn write_pattern_file(path: &Path, total_bytes: u64) {
    let file = File::create(path).expect("create payload file");
    let mut writer = BufWriter::with_capacity(CHUNK_BYTES, file);
    let mut buf = vec![0u8; CHUNK_BYTES];
    let mut remaining = total_bytes;
    let mut block_idx = 0u64;
    while remaining > 0 {
        let len = (remaining as usize).min(CHUNK_BYTES);
        fill_pattern_block(&mut buf[..len], block_idx);
        writer.write_all(&buf[..len]).expect("write payload chunk");
        remaining -= len as u64;
        block_idx += 1;
    }
    writer.flush().expect("flush payload file");
}

fn verify_pattern_file(path: &Path, expected_bytes: u64) {
    let meta = std::fs::metadata(path).expect("stat received file");
    assert_eq!(
        meta.len(),
        expected_bytes,
        "received file size mismatch: got {}, expected {expected_bytes}",
        meta.len()
    );
    let file = File::open(path).expect("open received file");
    let mut reader = BufReader::with_capacity(CHUNK_BYTES, file);
    let mut actual = vec![0u8; CHUNK_BYTES];
    let mut expected = vec![0u8; CHUNK_BYTES];
    let mut remaining = expected_bytes;
    let mut block_idx = 0u64;
    while remaining > 0 {
        let len = (remaining as usize).min(CHUNK_BYTES);
        reader
            .read_exact(&mut actual[..len])
            .expect("read received chunk");
        fill_pattern_block(&mut expected[..len], block_idx);
        assert_eq!(
            actual[..len],
            expected[..len],
            "byte-for-byte corruption detected in block {block_idx}"
        );
        remaining -= len as u64;
        block_idx += 1;
    }
}

fn leftovers(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).expect("read dir").flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.to_string_lossy().contains(".bridgepart") {
                out.push(p);
            }
        }
    }
    out
}

fn midi_is_silent(midi: &MockMidi, port: &str) -> bool {
    let mut tracker = NoteTracker::default();
    for (_, msg) in midi.written(port) {
        tracker.observe(&msg);
    }
    tracker.is_silent()
}

fn midi_has_active_notes(midi: &MockMidi, port: &str, expected_notes: &[u8]) -> bool {
    let written = midi.written(port);
    let mut active = [false; 128];
    let mut sustain = false;
    for (_, msg) in &written {
        if let [status, a, b] = msg.as_slice() {
            match status & 0xF0 {
                0x90 if *b > 0 => active[usize::from(*a & 0x7F)] = true,
                0x80 | 0x90 => active[usize::from(*a & 0x7F)] = false,
                0xB0 if *a == 64 => sustain = *b >= 64,
                0xB0 if *a == 123 || *a == 120 => active.fill(false),
                _ => {}
            }
        }
    }
    sustain && expected_notes.iter().all(|&n| active[usize::from(n)])
}

fn percentile(sorted: &[Duration], q: f64) -> Duration {
    assert!(!sorted.is_empty(), "percentile of empty slice");
    let idx = (((sorted.len() - 1) as f64) * q).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

async fn wait_mesh_connected(a: &TestNode, b: &TestNode, c: &TestNode, timeout: Duration) {
    for (x, y) in [(a, b), (b, a), (a, c), (c, a), (b, c), (c, b)] {
        assert!(
            x.handle.wait_connected(y.id, true, timeout).await,
            "mesh link failed to connect"
        );
    }
}

async fn arrange_linear_layout(a: &TestNode, b: &TestNode, c: &TestNode) {
    let converged = tokio::time::timeout(WAIT, async {
        loop {
            let la = a.handle.layout();
            if la.as_ref().is_some_and(|l| l.screens.len() == 3)
                && la == b.handle.layout()
                && la == c.handle.layout()
            {
                return la.expect("converged layout");
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("initial 3-node layout converged");

    let width = converged
        .screens
        .first()
        .map(|s| s.rect_mm.w)
        .expect("at least one screen");
    let mut ordered = converged.screens.into_vec();
    for s in &mut ordered {
        let slot = if s.device == a.id {
            0.0
        } else if s.device == b.id {
            1.0
        } else {
            2.0
        };
        s.rect_mm = RectMm {
            x: slot * width,
            y: 0.0,
            w: s.rect_mm.w,
            h: s.rect_mm.h,
        };
    }

    a.handle
        .set_layout(ordered)
        .expect("publish ordered layout [A | B | C]");

    let synced = tokio::time::timeout(WAIT, async {
        loop {
            let la = a.handle.layout();
            if let Some(ref l) = la
                && la == b.handle.layout()
                && la == c.handle.layout()
            {
                let x = |id| {
                    l.screens
                        .iter()
                        .find(|s| s.device == id)
                        .map(|s| s.rect_mm.x)
                };
                if let (Some(xa), Some(xb), Some(xc)) = (x(a.id), x(b.id), x(c.id))
                    && xa < xb
                    && xb < xc
                {
                    return;
                }
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(synced.is_ok(), "ordered layout [A | B | C] converged");
}

/// Pushes Node A's cursor across its right edge into Node B and centers it on B.
async fn cross_a_to_b(ma: &MockPlatform, mb: &MockPlatform) {
    mb.injector.clear();
    let entered = tokio::time::timeout(WAIT, async {
        loop {
            ma.capture.emit(CaptureEvent::Motion {
                x: 1918,
                y: 540,
                dx: 8,
                dy: 0,
            });
            if mb
                .injector
                .wait_for(Duration::from_millis(120), |l| {
                    l.iter().any(|e| matches!(e, Injected::MoveAbs { .. }))
                })
                .await
            {
                return;
            }
            // If A grabbed input toward another peer (e.g. C before B's permissions arrived),
            // pull the cursor home with the emergency hotkey and retry crossing into B.
            if ma.capture.is_grabbed() {
                for (k, down) in [
                    (HidUsage::LEFT_CTRL, true),
                    (HidUsage::LEFT_ALT, true),
                    (HidUsage::LEFT_SHIFT, true),
                    (HidUsage::ESCAPE, true),
                    (HidUsage::ESCAPE, false),
                    (HidUsage::LEFT_SHIFT, false),
                    (HidUsage::LEFT_ALT, false),
                    (HidUsage::LEFT_CTRL, false),
                ] {
                    ma.capture.emit(CaptureEvent::Key {
                        usage: k,
                        down,
                        repeat: false,
                    });
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    })
    .await;
    assert!(
        entered.is_ok(),
        "cursor crossed from A to B (grabbed={})",
        ma.capture.is_grabbed()
    );
    // Move cursor towards the center of B's 1920x1080 screen so oscillating motions stay on B.
    ma.capture.emit(CaptureEvent::Motion {
        x: 0,
        y: 0,
        dx: 600,
        dy: 0,
    });
    tokio::time::sleep(Duration::from_millis(25)).await;
}

/// Runs cursor motion + keystrokes from A -> B, collecting capture-to-injection key latencies.
async fn pump_input_burst(
    ma: &MockPlatform,
    mb: &MockPlatform,
    samples: usize,
    stop: Option<&AtomicBool>,
) -> (Vec<Duration>, usize) {
    let mut latencies = Vec::with_capacity(samples);
    let mut motions = 0usize;
    for i in 0..samples {
        if stop.is_some_and(|flag| flag.load(Ordering::Acquire)) && latencies.len() >= 25 {
            break;
        }
        // Small oscillating cursor movements centered on B.
        let sign = if i % 2 == 0 { 1 } else { -1 };
        for step in 0..3 {
            ma.capture.emit(CaptureEvent::Motion {
                x: 0,
                y: 0,
                dx: 6 * sign,
                dy: if step == 1 { 4 * sign } else { -2 * sign },
            });
            motions += 1;
        }

        let usage = HidUsage(0x04 + (i % 20) as u16);
        mb.injector.clear();
        let t0 = Instant::now();
        ma.capture.emit(CaptureEvent::Key {
            usage,
            down: true,
            repeat: false,
        });
        let delivered_down = mb
            .injector
            .wait_for(Duration::from_secs(10), |l| {
                l.contains(&Injected::Key { usage, down: true })
            })
            .await;
        let dt = t0.elapsed();
        assert!(delivered_down, "key down {usage:?} delivered on B");
        latencies.push(dt);

        ma.capture.emit(CaptureEvent::Key {
            usage,
            down: false,
            repeat: false,
        });
        let delivered_up = mb
            .injector
            .wait_for(Duration::from_secs(10), |l| {
                l.contains(&Injected::Key { usage, down: false })
            })
            .await;
        assert!(delivered_up, "key up {usage:?} delivered on B");
    }
    (latencies, motions)
}

/// Runs a NoteOn/NoteOff + CC stream from A's instrument to B and C.
async fn pump_midi_burst(
    ma_midi: &MockMidi,
    pairs: usize,
    base_note: u8,
    stop: Option<&AtomicBool>,
) -> usize {
    let mut sent = 0usize;
    for i in 0..pairs {
        if stop.is_some_and(|flag| flag.load(Ordering::Acquire)) && sent >= 40 {
            break;
        }
        let note = base_note + (i % 24) as u8;
        assert!(ma_midi.play(INSTRUMENT, &[0x90, note, 100]));
        assert!(ma_midi.play(INSTRUMENT, &[0xB0, 1, (i % 128) as u8]));
        assert!(ma_midi.play(INSTRUMENT, &[0x80, note, 0]));
        sent += 3;
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    sent
}

/// Exercises Fleet Control commands across all 3 nodes (`SetVolume`, `Media`, `PingDevice`).
async fn run_fleet_control_round(
    a: &StressNode,
    b: &StressNode,
    c: &StressNode,
    vol_b: u8,
    vol_c: u8,
    vol_a: u8,
) -> usize {
    let mut executed = 0usize;

    let cmds = [
        (&a.control, b.node.id, ControlCommand::SetVolume(vol_b)),
        (
            &a.control,
            b.node.id,
            ControlCommand::Media(MediaAction::PlayPause),
        ),
        (&a.control, b.node.id, ControlCommand::PingDevice),
        (&a.control, c.node.id, ControlCommand::SetVolume(vol_c)),
        (
            &a.control,
            c.node.id,
            ControlCommand::Media(MediaAction::Next),
        ),
        (&a.control, c.node.id, ControlCommand::PingDevice),
        (&b.control, c.node.id, ControlCommand::PingDevice),
        (&c.control, a.node.id, ControlCommand::SetVolume(vol_a)),
        (
            &c.control,
            a.node.id,
            ControlCommand::Media(MediaAction::Prev),
        ),
        (&c.control, a.node.id, ControlCommand::PingDevice),
    ];

    for (sender, target, cmd) in cmds {
        let res = sender
            .send_command(target, cmd)
            .await
            .expect("fleet control command completed");
        assert!(res.ok, "fleet control command failed: {res:?}");
        executed += 1;
    }
    executed
}

#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn three_node_concurrent_stress_loss_disconnect_and_recovery() {
    bridge_testkit::fine_timers();
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_test_writer()
        .try_init();

    let full_100mb = std::env::var("BRIDGE_STRESS_100MB")
        .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let file_bytes: u64 = if full_100mb {
        100 * 1024 * 1024
    } else {
        8 * 1024 * 1024
    };
    let transfer_timeout = if full_100mb {
        Duration::from_secs(360)
    } else {
        Duration::from_secs(120)
    };
    let resume_trigger = file_bytes / 4;

    let root = scratch(if full_100mb { "100mb" } else { "8mb" });
    let src_dir = root.join("src");
    std::fs::create_dir_all(&src_dir).expect("create src dir");
    let src_file = src_dir.join("stress-payload.bin");
    write_pattern_file(&src_file, file_bytes);

    let net = Network::new(202_602);
    // 5% packet loss across the simulated 3-node LAN mesh.
    // Phase 1 caps bandwidth gently for the 8 MiB CI mode so the mid-transfer cut reliably
    // happens before the file finishes; full 100 MiB mode runs uncapped at line rate.
    let phase1_link = LinkConfig {
        latency: Duration::from_micros(250),
        jitter: Duration::from_micros(100),
        loss: LOSS_RATE,
        bandwidth_bps: if full_100mb { None } else { Some(32_000_000) },
        queue_bytes: 2 << 20,
    };
    let uncapped_lossy_link = LinkConfig {
        latency: Duration::from_micros(250),
        jitter: Duration::from_micros(100),
        loss: LOSS_RATE,
        bandwidth_bps: None,
        queue_bytes: 2 << 20,
    };
    net.set_default_link(phase1_link);

    let bus = MemoryBus::new();
    let mut specs = mutually_trusting(&net, 3)
        .expect("mutually trusting specs")
        .into_iter();
    let a = start_stress_node(
        specs.next().expect("spec A"),
        "alpha",
        &bus,
        root.join("dl-alpha"),
        Some(INSTRUMENT),
    );
    let b = start_stress_node(
        specs.next().expect("spec B"),
        "beta",
        &bus,
        root.join("dl-beta"),
        None,
    );
    let c = start_stress_node(
        specs.next().expect("spec C"),
        "gamma",
        &bus,
        root.join("dl-gamma"),
        None,
    );

    a.node.handle.dial(b.node.addr, b.node.id);
    a.node.handle.dial(c.node.addr, c.node.id);
    b.node.handle.dial(c.node.addr, c.node.id);
    wait_mesh_connected(&a.node, &b.node, &c.node, WAIT).await;
    arrange_linear_layout(&a.node, &b.node, &c.node).await;

    let midi_port = format!("{INSTRUMENT} via alpha");
    let ports_ready = tokio::time::timeout(WAIT, async {
        while !b.midi.virtual_ports().contains(&midi_port)
            || !c.midi.virtual_ports().contains(&midi_port)
        {
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await;
    assert!(
        ports_ready.is_ok(),
        "MIDI virtual port '{midi_port}' appeared on B and C"
    );

    // Wait briefly for clock sync samples before starting concurrent stress streams.
    tokio::time::sleep(Duration::from_millis(300)).await;

    // -------------------------------------------------------------------------
    // Phase 1: Start file transfer A -> B while running Input, MIDI, and Fleet
    //          Control concurrently under 5% packet loss.
    // -------------------------------------------------------------------------
    let transfer_started = Instant::now();
    let tid = a
        .files
        .send(b.node.id, vec![src_file.clone()])
        .await
        .expect("start file transfer");

    // Ensure B's and C's Permissions frames on the ordered Control streams have been
    // processed by A (and any simultaneous-dial tie-break has settled) before crossing
    // A's right edge and starting post-recovery MIDI/Fleet streams.
    for (label, target) in [("B", b.node.id), ("C", c.node.id)] {
        let ready = tokio::time::timeout(WAIT, async {
            loop {
                if let Ok(res) = a
                    .control
                    .send_command(target, ControlCommand::PingDevice)
                    .await
                    && res.ok
                {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await;
        assert!(ready.is_ok(), "post-reconnect ping A -> {label} ok");
    }

    cross_a_to_b(&a.mock, &b.mock).await;

    let progress_reached = AtomicBool::new(false);
    let progress_watcher = async {
        tokio::time::timeout(transfer_timeout, async {
            while b
                .files
                .get(tid)
                .is_none_or(|s| s.done_bytes < resume_trigger)
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            progress_reached.store(true, Ordering::Release);
        })
        .await
        .expect("transfer reached mid-transfer cut threshold");
    };

    let ((), (phase1_latencies, phase1_motions), phase1_midi_sent, phase1_fleet_cmds) = tokio::join!(
        progress_watcher,
        pump_input_burst(
            &a.mock,
            &b.mock,
            if full_100mb { 100 } else { 50 },
            Some(&progress_reached),
        ),
        pump_midi_burst(
            &a.midi,
            if full_100mb { 120 } else { 60 },
            48,
            Some(&progress_reached),
        ),
        run_fleet_control_round(&a, &b, &c, 62, 48, 77),
    );

    let pre_cut_status = b.files.get(tid).expect("transfer status before cut");
    assert_eq!(
        pre_cut_status.state,
        TransferState::Running,
        "transfer must still be running when mid-transfer disconnect triggers (done={} / {})",
        pre_cut_status.done_bytes,
        pre_cut_status.bytes
    );

    // -------------------------------------------------------------------------
    // Phase 2: Hold active keys + MIDI notes + sustain pedal, then cut network,
    //          verify 0 stuck keys & 0 stuck MIDI notes, simulate network change
    //          (`on_network_changed`) and reconnect.
    // -------------------------------------------------------------------------
    let held_keys = [HidUsage::LEFT_SHIFT, HidUsage::LEFT_CTRL, HidUsage::A];
    for key in held_keys {
        a.mock.capture.emit(CaptureEvent::Key {
            usage: key,
            down: true,
            repeat: false,
        });
    }
    a.mock.capture.emit(CaptureEvent::Button {
        button: MouseButton::Left,
        down: true,
    });
    assert!(
        b.mock
            .injector
            .wait_for(WAIT, |l| {
                l.contains(&Injected::Button {
                    button: MouseButton::Left,
                    down: true,
                }) && held_keys.iter().all(|&u| {
                    l.contains(&Injected::Key {
                        usage: u,
                        down: true,
                    })
                })
            })
            .await,
        "held keys and button reached B before cut"
    );
    assert_eq!(
        b.mock.injector.held_keys().len(),
        held_keys.len(),
        "B sees all {} keys held before disconnect",
        held_keys.len()
    );

    let held_notes: [u8; 4] = [60, 64, 67, 72];
    for &note in &held_notes {
        assert!(a.midi.play(INSTRUMENT, &[0x90, note, 110]));
    }
    assert!(a.midi.play(INSTRUMENT, &[0xB0, 64, 127]));
    let midi_held_arrived = tokio::time::timeout(WAIT, async {
        while !midi_has_active_notes(&b.midi, &midi_port, &held_notes)
            || !midi_has_active_notes(&c.midi, &midi_port, &held_notes)
        {
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await;
    assert!(
        midi_held_arrived.is_ok(),
        "held MIDI chord + sustain arrived on B and C before cut"
    );

    // Trigger hard disconnect of Node A from B and C (simulated Wi-Fi drop / roam).
    let cut_at = Instant::now();
    net.partition(a.node.addr, b.node.addr);
    net.partition(a.node.addr, c.node.addr);

    assert!(
        a.node.handle.wait_connected(b.node.id, false, WAIT).await,
        "A detected disconnect from B"
    );
    assert!(
        b.node.handle.wait_connected(a.node.id, false, WAIT).await,
        "B detected disconnect from A"
    );
    assert!(
        c.node.handle.wait_connected(a.node.id, false, WAIT).await,
        "C detected disconnect from A"
    );

    // Assert 0 stuck keys on B (auto-released on peer loss) and grab released on A.
    let keys_released = tokio::time::timeout(WAIT, async {
        while !b.mock.injector.held_keys().is_empty()
            || !b.mock.injector.log().contains(&Injected::Button {
                button: MouseButton::Left,
                down: false,
            })
        {
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await;
    assert!(
        keys_released.is_ok(),
        "B auto-released all held keys and buttons after disconnect (held={:?})",
        b.mock.injector.held_keys()
    );
    assert!(b.mock.injector.held_keys().is_empty());
    assert!(c.mock.injector.held_keys().is_empty());

    let grab_released = tokio::time::timeout(WAIT, async {
        while a.mock.capture.is_grabbed() {
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await;
    assert!(
        grab_released.is_ok(),
        "A released local input grab on peer loss"
    );

    // Physical user releases keys while disconnected.
    for key in held_keys {
        a.mock.capture.emit(CaptureEvent::Key {
            usage: key,
            down: false,
            repeat: false,
        });
    }
    a.mock.capture.emit(CaptureEvent::Button {
        button: MouseButton::Left,
        down: false,
    });

    // Assert 0 stuck MIDI notes and 0 stuck sustain pedals on BOTH B and C.
    let midi_silenced = tokio::time::timeout(WAIT, async {
        while !midi_is_silent(&b.midi, &midi_port) || !midi_is_silent(&c.midi, &midi_port) {
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await;
    assert!(
        midi_silenced.is_ok(),
        "B and C silenced all held MIDI notes and pedals after disconnect"
    );

    // Restore network (uncapped line rate with 5% packet loss) and trigger `on_network_changed`.
    net.set_default_link(uncapped_lossy_link);
    net.heal(a.node.addr, b.node.addr);
    net.heal(a.node.addr, c.node.addr);
    a.node.handle.network_seen(Some([0x5A; 32]));
    a.node.handle.on_network_changed();
    b.node.handle.on_network_changed();
    c.node.handle.on_network_changed();
    // Ensure fast immediate redial even if dial_loop is mid-backoff.
    a.node.handle.dial(b.node.addr, b.node.id);
    a.node.handle.dial(c.node.addr, c.node.id);
    wait_mesh_connected(&a.node, &b.node, &c.node, WAIT).await;
    let outage_elapsed = cut_at.elapsed();

    // -------------------------------------------------------------------------
    // Phase 3: Post-recovery concurrent workloads while BLAKE3-resumed transfer
    //          completes.
    // -------------------------------------------------------------------------
    // Ensure B's and C's Permissions frames on the ordered Control streams have been
    // processed by A (and any simultaneous-dial tie-break has settled) before crossing
    // A's right edge and starting post-recovery MIDI/Fleet streams.
    for (label, target) in [("B", b.node.id), ("C", c.node.id)] {
        let ready = tokio::time::timeout(WAIT, async {
            loop {
                if let Ok(res) = a
                    .control
                    .send_command(target, ControlCommand::PingDevice)
                    .await
                    && res.ok
                {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await;
        assert!(ready.is_ok(), "post-reconnect ping A -> {label} ok");
    }

    cross_a_to_b(&a.mock, &b.mock).await;

    let midi_b_before_p3 = b.midi.written(&midi_port).len();
    let midi_c_before_p3 = c.midi.written(&midi_port).len();
    let p3_midi_pairs = if full_100mb { 150 } else { 80 };

    let ((phase3_latencies, phase3_motions), phase3_midi_sent, phase3_fleet_cmds) = tokio::join!(
        pump_input_burst(&a.mock, &b.mock, if full_100mb { 150 } else { 70 }, None),
        pump_midi_burst(&a.midi, p3_midi_pairs, 52, None),
        run_fleet_control_round(&a, &b, &c, 84, 35, 91),
    );

    // Verify post-recovery MIDI arrived on both B and C and ends completely silent.
    assert!(
        b.midi
            .wait_written(&midi_port, midi_b_before_p3 + phase3_midi_sent, WAIT)
            .await,
        "all post-recovery MIDI events arrived on B (got {}, expected >= {})",
        b.midi.written(&midi_port).len(),
        midi_b_before_p3 + phase3_midi_sent,
    );
    assert!(
        c.midi
            .wait_written(&midi_port, midi_c_before_p3 + phase3_midi_sent, WAIT)
            .await,
        "all post-recovery MIDI events arrived on C (got {}, expected >= {})",
        c.midi.written(&midi_port).len(),
        midi_c_before_p3 + phase3_midi_sent,
    );
    assert!(
        midi_is_silent(&b.midi, &midi_port),
        "0 stuck MIDI notes on B after recovery"
    );
    assert!(
        midi_is_silent(&c.midi, &midi_port),
        "0 stuck MIDI notes on C after recovery"
    );

    // Wait for the resumed file transfer to finish on both A and B.
    let got_b = b
        .files
        .wait(tid, transfer_timeout)
        .await
        .expect("receiver completed transfer");
    let got_a = a
        .files
        .wait(tid, transfer_timeout)
        .await
        .expect("sender completed transfer");
    let transfer_elapsed = transfer_started.elapsed();

    assert_eq!(got_a.state, TransferState::Done, "sender transfer state");
    assert_eq!(got_b.state, TransferState::Done, "receiver transfer state");
    assert!(
        got_b.resumed_bytes >= file_bytes / 8,
        "expected BLAKE3 resume >= {} bytes, got {} bytes",
        file_bytes / 8,
        got_b.resumed_bytes
    );
    assert!(
        leftovers(&b.downloads).is_empty(),
        "no .bridgepart leftovers remain: {:?}",
        leftovers(&b.downloads)
    );

    let dest_file = b.downloads.join("stress-payload.bin");
    verify_pattern_file(&dest_file, file_bytes);

    // Verify Fleet Control actions were genuinely applied on all 3 nodes.
    let actions_a = a.mock.device_control.actions();
    let actions_b = b.mock.device_control.actions();
    let actions_c = c.mock.device_control.actions();
    assert!(actions_b.contains(&MockControlAction::SetVolume(62)));
    assert!(actions_b.contains(&MockControlAction::SetVolume(84)));
    assert!(actions_b.contains(&MockControlAction::Media(MediaAction::PlayPause)));
    assert!(actions_b.contains(&MockControlAction::Ping));
    assert!(actions_c.contains(&MockControlAction::SetVolume(48)));
    assert!(actions_c.contains(&MockControlAction::SetVolume(35)));
    assert!(actions_c.contains(&MockControlAction::Media(MediaAction::Next)));
    assert!(actions_c.contains(&MockControlAction::Ping));
    assert!(actions_a.contains(&MockControlAction::SetVolume(77)));
    assert!(actions_a.contains(&MockControlAction::SetVolume(91)));
    assert!(actions_a.contains(&MockControlAction::Media(MediaAction::Prev)));
    assert!(actions_a.contains(&MockControlAction::Ping));

    // Final stuck-key check across all 3 nodes.
    assert!(a.mock.injector.held_keys().is_empty(), "0 stuck keys on A");
    assert!(b.mock.injector.held_keys().is_empty(), "0 stuck keys on B");
    assert!(c.mock.injector.held_keys().is_empty(), "0 stuck keys on C");

    let mut all_latencies = Vec::with_capacity(phase1_latencies.len() + phase3_latencies.len());
    all_latencies.extend(phase1_latencies);
    all_latencies.extend(phase3_latencies);
    all_latencies.sort();

    let p50 = percentile(&all_latencies, 0.50);
    let p95 = percentile(&all_latencies, 0.95);
    let p99 = percentile(&all_latencies, 0.99);
    let max_lat = *all_latencies.last().expect("at least one latency sample");

    let stats = net.stats();
    let actual_loss_pct = if stats.sent > 0 {
        (stats.lost as f64 / stats.sent as f64) * 100.0
    } else {
        0.0
    };
    let mb_total = file_bytes as f64 / (1024.0 * 1024.0);
    let mb_resumed = got_b.resumed_bytes as f64 / (1024.0 * 1024.0);
    let throughput_mbs = mb_total / transfer_elapsed.as_secs_f64();
    let throughput_mbps = (file_bytes as f64 * 8.0) / transfer_elapsed.as_secs_f64() / 1e6;
    let total_motions = phase1_motions + phase3_motions;
    let total_midi_events = phase1_midi_sent + phase3_midi_sent + held_notes.len() + 1;
    let total_fleet_cmds = phase1_fleet_cmds + phase3_fleet_cmds;

    eprintln!(
        "\n=== Bridge v0.2.0 3-Node Concurrent Stress Metrics ({:.0} MiB, 5% loss) ===\n\
         File transfer:   {mb_total:.1} MiB in {:.2}s ({throughput_mbs:.2} MiB/s, {throughput_mbps:.1} Mbit/s)\n\
         BLAKE3 resume:   {mb_resumed:.2} MiB resumed after {:.2}s outage; byte-for-byte OK, 0 leftovers\n\
         Network stats:   sent={}, delivered={}, lost={} ({actual_loss_pct:.2}%), partitioned={}\n\
         Input latency:   samples={}, motions={total_motions}, p50={p50:?}, p95={p95:?}, p99={p99:?}, max={max_lat:?}\n\
         Input safety:    0 stuck keys on A/B/C (disconnect auto-release verified)\n\
         MIDI stream:     sent={total_midi_events}, recv_B={}, recv_C={}, 0 stuck notes/pedals\n\
         Fleet Control:   {total_fleet_cmds}/{total_fleet_cmds} commands OK (SetVolume, Media, PingDevice across A/B/C)\n\
         ==========================================================================",
        mb_total,
        transfer_elapsed.as_secs_f64(),
        outage_elapsed.as_secs_f64(),
        stats.sent,
        stats.delivered,
        stats.lost,
        stats.partitioned,
        all_latencies.len(),
        b.midi.written(&midi_port).len(),
        c.midi.written(&midi_port).len(),
    );

    // Sanity bound on p99 input latency even under 5% packet loss + concurrent bulk transfer.
    assert!(
        p99 < Duration::from_millis(500),
        "input p99 latency under 5% loss + bulk load was excessive: {p99:?}"
    );

    a.node.handle.shutdown().await;
    b.node.handle.shutdown().await;
    c.node.handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&root);
}
