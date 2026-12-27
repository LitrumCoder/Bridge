#![allow(clippy::print_stderr)]

use std::collections::HashSet;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use bridge_core::input::RouterEvent;
use bridge_core::midi::JitterConfig;
use bridge_core::state::StateCommand;
use bridge_daemon::{
    AUTOSTART_ID, LicenseStore, LogLayer, NodeBuilder, NodeEvent, Services, TrustStore, autostart,
    bind_transport, config, ipc_handler, transfer_entry,
};
use bridge_discovery::LanDiscovery;
use bridge_feature_clipboard::{ClipboardConfig, ClipboardFeature};
use bridge_feature_control::{ControlConfig, ControlEvent, ControlFeature};
use bridge_feature_files::{CursorEvent, DragWiring, FilesConfig, FilesEvent, FilesFeature};
use bridge_feature_input::{InputConfig, InputFeature, Wake};
use bridge_feature_midi::{MidiConfig, MidiFeature};
use bridge_ipc::{IpcClient, IpcServer, PeerTelemetry, PlatformCaps, UiEvent, default_endpoint};
use bridge_platform::{
    CaptureSink, InputCapture, InputInjector, LocalScreen, Platform, PlatformError, ScreenInfo,
};
use bridge_protocol::fleet::StateRequest;
use bridge_protocol::input::{HidUsage, LayoutTag, LockState, MouseButton};
use bridge_protocol::{DeviceId, FeatureId};
use bridge_transport::DeviceIdentity;
use clap::Parser;
use tokio::sync::Notify;
use tracing::{info, warn};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

#[derive(Parser)]
#[command(name = "bridged", version, about = "Bridge background service")]
struct Args {
    /// Name shown to other devices (defaults to the host name).
    #[arg(long)]
    name: Option<String>,
    #[arg(long, default_value = "0.0.0.0:47800")]
    listen: SocketAddr,
    /// Where the identity, trust store and settings live (default: per-user data directory).
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// Keep a connection to a paired device at ADDR: `ADDR=DEVICE_ID` (manual add by IP).
    #[arg(long = "connect", value_name = "ADDR=DEVICE_ID")]
    connect: Vec<String>,
    /// Do not announce or browse with mDNS (manual addresses only).
    #[arg(long)]
    no_mdns: bool,
    /// Announce only the fingerprint, not the device name.
    #[arg(long)]
    hide_name: bool,
    /// Do not share the mouse and keyboard (no input hooks).
    #[arg(long)]
    no_input: bool,
    /// Do not share the clipboard.
    #[arg(long)]
    no_clipboard: bool,
    /// Do not send or receive files.
    #[arg(long)]
    no_files: bool,
    /// Do not forward MIDI.
    #[arg(long)]
    no_midi: bool,
    /// Disable Fleet Control telemetry and remote device control.
    #[arg(long)]
    no_control: bool,
    /// Where received files go (default: Downloads/Bridge).
    #[arg(long)]
    download_dir: Option<PathBuf>,
    /// IPC endpoint (named pipe or socket path).
    #[arg(long)]
    ipc: Option<String>,
}

fn main() -> ExitCode {
    #[cfg(target_os = "macos")]
    {
        bridge_platform::macos::run_with_app_loop(run_daemon)
    }
    #[cfg(not(target_os = "macos"))]
    {
        run_daemon()
    }
}

fn run_daemon() -> ExitCode {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("bridged: {e}");
            return ExitCode::FAILURE;
        }
    };
    runtime.block_on(async_main())
}

async fn async_main() -> ExitCode {
    let services = Services::default();
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .with(LogLayer::new(services.logs.clone()))
        .init();
    match run(Args::parse(), services).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("bridged: {e}");
            ExitCode::FAILURE
        }
    }
}

fn detect_session() -> String {
    if cfg!(windows) {
        "windows".into()
    } else if cfg!(target_os = "macos") {
        "macos".into()
    } else {
        let force_x11 = std::env::var("BRIDGE_INPUT_BACKEND").is_ok_and(|v| v == "x11");
        if !force_x11
            && (std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v == "wayland")
                || std::env::var_os("WAYLAND_DISPLAY").is_some())
        {
            "wayland".into()
        } else {
            "x11".into()
        }
    }
}

struct FallbackCapture;
impl InputCapture for FallbackCapture {
    fn start(&self, _sink: Arc<dyn CaptureSink>) -> Result<(), PlatformError> {
        Ok(())
    }
    fn set_grab(&self, _grab: bool) {}
    fn warp(&self, _x: i32, _y: i32) {}
    fn stop(&self) {}
}

struct FallbackInjector;
impl InputInjector for FallbackInjector {
    fn move_abs(&self, _screen: u32, _x: i32, _y: i32) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("fallback input mode".into()))
    }
    fn move_rel(&self, _dx: i32, _dy: i32) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("fallback input mode".into()))
    }
    fn key(&self, _usage: HidUsage, _down: bool) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("fallback input mode".into()))
    }
    fn button(&self, _button: MouseButton, _down: bool) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("fallback input mode".into()))
    }
    fn wheel(&self, _dx: i32, _dy: i32) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("fallback input mode".into()))
    }
    fn text(&self, _text: &str) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("fallback input mode".into()))
    }
    fn set_layout(&self, _tag: &LayoutTag) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("fallback input mode".into()))
    }
    fn set_locks(&self, _locks: LockState) -> Result<(), PlatformError> {
        Ok(())
    }
}

struct FallbackScreens;
impl ScreenInfo for FallbackScreens {
    fn screens(&self) -> Vec<LocalScreen> {
        Vec::new()
    }
    fn layout_tag(&self) -> Option<LayoutTag> {
        None
    }
    fn locks(&self) -> LockState {
        LockState::default()
    }
}

fn fallback_platform() -> Platform {
    Platform {
        capture: Arc::new(FallbackCapture),
        injector: Arc::new(FallbackInjector),
        screens: Arc::new(FallbackScreens),
    }
}

async fn run(args: Args, mut services: Services) -> Result<(), String> {
    let endpoint = args.ipc.clone().unwrap_or_else(default_endpoint);
    if IpcClient::connect(&endpoint).await.is_ok() {
        return Err("another bridged is already running for this user".into());
    }

    let data_dir = match args.data_dir {
        Some(d) => d,
        None => directories::ProjectDirs::from("", "", "Bridge")
            .ok_or("cannot determine the data directory")?
            .data_dir()
            .to_path_buf(),
    };
    let identity =
        DeviceIdentity::load_or_create(&data_dir.join("identity")).map_err(|e| e.to_string())?;
    let id = identity.id();
    let trust =
        TrustStore::open(&data_dir.join("trust.toml")).map_err(|e| format!("trust store: {e}"))?;
    let license = LicenseStore::open(&data_dir.join("license.toml"))
        .map_err(|e| format!("license store: {e}"))?;
    let license_status = license.status();
    info!(
        tier = %license_status.tier,
        trial_days_left = license_status.trial_days_left,
        max_devices = license_status.max_devices,
        "license initialized"
    );

    let config_path = data_dir.join("config.toml");
    let mut cfg = config::load(&config_path);
    if args.hide_name {
        cfg.hide_name = true;
    }
    let default_downloads = args
        .download_dir
        .clone()
        .or_else(|| (!cfg.download_dir.is_empty()).then(|| PathBuf::from(&cfg.download_dir)))
        .or_else(|| {
            directories::UserDirs::new().and_then(|u| u.download_dir().map(|d| d.join("Bridge")))
        })
        .unwrap_or_else(|| data_dir.join("received"));

    let settings = cfg
        .clone()
        .into_settings(autostart::is_enabled(AUTOSTART_ID), &default_downloads);
    services.config_path = Some(config_path);
    services.autostart_exe = std::env::current_exe().ok();
    services
        .clipboard_history
        .set_enabled(settings.clipboard_history_enabled);
    *services.settings.lock().unwrap_or_else(|p| p.into_inner()) = settings.clone();

    let mut caps = PlatformCaps {
        os: std::env::consts::OS.to_owned(),
        session: detect_session(),
        ..PlatformCaps::default()
    };

    let name = args.name.unwrap_or_else(host_name);
    let transport =
        bind_transport(args.listen, identity, trust.clone()).map_err(|e| e.to_string())?;
    let profiles_path = data_dir.join("profiles.toml");
    let trust_for_features = trust.clone();
    let mut builder = NodeBuilder::new(name.clone(), trust)
        .license(license)
        .hide_name(settings.hide_name)
        .profiles(
            bridge_daemon::profiles::load(&profiles_path),
            Some(profiles_path),
        );

    let mut files = None;
    if !args.no_files {
        let post = builder.local_sender(FeatureId::FILES).into_post();
        let (link, incoming) = builder.bulk();
        let mut fcfg = FilesConfig::new(PathBuf::from(&settings.download_dir));
        fcfg.staging_dir = data_dir.join("staging");
        fcfg.state_dir = Some(data_dir.join("transfers"));
        fcfg.confirm_incoming = settings.confirm_incoming_files;
        let (mut feature, handle) = FilesFeature::new(fcfg, link, incoming, post);
        let ui_events = services.events.clone();
        feature = feature.on_event(Arc::new(move |ev| match ev {
            FilesEvent::IncomingOffer {
                id,
                peer,
                items,
                bytes,
                names,
            } => {
                ui_events.push(UiEvent::IncomingTransfer {
                    id: id.to_string(),
                    device: peer,
                    items,
                    bytes,
                    names,
                });
            }
            FilesEvent::Updated(status) => {
                ui_events.push(UiEvent::TransferUpdated(transfer_entry(status)));
            }
        }));
        services.files = Some(handle);
        files = Some(feature);
    }

    let mut screens_source = None;
    let hotkeys = config::parse_hotkeys(&settings.hotkeys).unwrap_or_default();
    let input_cfg = InputConfig {
        swap_ctrl_cmd: settings.swap_ctrl_cmd,
        hotkeys,
    };

    if !args.no_input {
        match bridge_platform::native() {
            Ok(platform) => {
                caps.input_capture = true;
                caps.input_inject = true;
                let local = builder.local_sender(FeatureId::INPUT);
                let screens = platform.screens.clone();
                let mut feature =
                    InputFeature::new(id, platform, input_cfg, Arc::new(move || local.post(Wake)))
                        .map_err(|e| format!("input: {e}"))?;
                services.input = Some(feature.control());
                if let Some(f) = files.take() {
                    let (wired, has_drag) = with_drag(f, &feature);
                    caps.drag = has_drag;
                    files = Some(wired);
                }
                feature = wire_router_events(feature, &services);
                builder = builder
                    .screens(screens.screens())
                    .feature(feature)
                    .map_err(|e| e.to_string())?;
                screens_source = Some(screens);
            }
            Err(e) => {
                warn!("mouse and keyboard sharing is unavailable: {e}");
                caps.notes.push(format!("Input: {e}"));
                if caps.session == "wayland" {
                    caps.hotkey_fallback_needed = true;
                    let local = builder.local_sender(FeatureId::INPUT);
                    if let Ok(mut feature) = InputFeature::new(
                        id,
                        fallback_platform(),
                        input_cfg,
                        Arc::new(move || local.post(Wake)),
                    ) {
                        services.input = Some(feature.control());
                        feature = wire_router_events(feature, &services);
                        builder = builder.feature(feature).map_err(|e| e.to_string())?;
                    }
                }
            }
        }
    }

    if let Some(f) = files {
        builder = builder.feature(f).map_err(|e| e.to_string())?;
    }

    if !args.no_midi {
        match bridge_platform::native_midi() {
            Ok(ports) => {
                caps.midi = true;
                let post = builder.local_sender(FeatureId::MIDI).into_post();
                let mut mcfg = MidiConfig::new(name.clone());
                mcfg.jitter = JitterConfig {
                    buffer_us: u64::from(settings.midi_buffer_ms) * 1_000,
                    adaptive: settings.midi_adaptive,
                    ..JitterConfig::default()
                };
                if !settings.midi_allowed_ports.is_empty() {
                    mcfg.allowed_ports = Some(
                        settings
                            .midi_allowed_ports
                            .iter()
                            .cloned()
                            .collect::<HashSet<_>>(),
                    );
                }
                let (feature, stats) = MidiFeature::new(ports, mcfg, post);
                services.midi = Some(stats);
                builder = builder.feature(feature).map_err(|e| e.to_string())?;
            }
            Err(e) => {
                warn!("MIDI forwarding is unavailable: {e}");
                caps.notes.push(format!("MIDI: {e}"));
            }
        }
    }

    if !args.no_clipboard {
        match bridge_platform::native_clipboard() {
            Ok(clipboard) => {
                let post = builder.local_sender(FeatureId::CLIPBOARD).into_post();
                let ccfg = ClipboardConfig {
                    staging_dir: data_dir.join("staging").join("clipboard"),
                    ..ClipboardConfig::default()
                };
                match ClipboardFeature::new(clipboard, ccfg, post) {
                    Ok(mut f) => {
                        let history = services.clipboard_history.clone();
                        let trust_clip = trust_for_features.clone();
                        let local_name = name.clone();
                        f = f.with_text_observer(Arc::new(move |source, text, concealed| {
                            let source_name = match source {
                                None => local_name.clone(),
                                Some(peer) => trust_clip
                                    .get(&peer)
                                    .and_then(|p| p.name)
                                    .unwrap_or_else(|| peer.fingerprint()),
                            };
                            history.record(&text, concealed, source, source_name);
                        }));
                        services.clipboard = Some(f.handle());
                        caps.clipboard = true;
                        builder = builder.feature(f).map_err(|e| e.to_string())?;
                    }
                    Err(e) => {
                        warn!("clipboard sharing is unavailable: {e}");
                        caps.notes.push(format!("Clipboard: {e}"));
                    }
                }
            }
            Err(e) => {
                warn!("clipboard sharing is unavailable: {e}");
                caps.notes.push(format!("Clipboard: {e}"));
            }
        }
    }

    let mut control_events_rx = None;
    if !args.no_control {
        let controller = bridge_platform::native_device_control();
        let post = builder.local_sender(FeatureId::CONTROL).into_post();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let (mut feature, handle) = ControlFeature::new(controller, ControlConfig::default(), post);
        feature = feature.on_event(Arc::new(move |ev| {
            let _ = tx.send(ev);
        }));
        services.control = Some(handle);
        control_events_rx = Some(rx);
        builder = builder.feature(feature).map_err(|e| e.to_string())?;
    }

    services.caps = caps;

    if !args.no_mdns {
        match LanDiscovery::start(id) {
            Ok(d) => builder = builder.discovery(d),
            Err(e) => warn!("LAN discovery is unavailable, only manual addresses will work: {e}"),
        }
    }
    let node = builder.start(transport).map_err(|e| e.to_string())?;
    info!(device = %id.to_base32(), %name, listen = %node.status().listen, "bridged started");

    if let Some(mut rx) = control_events_rx {
        let node_ctrl = node.clone();
        let trust_ctrl = trust_for_features.clone();
        let ui_ctrl = services.events.clone();
        tokio::spawn(async move {
            while let Some(ev) = rx.recv().await {
                match ev {
                    ControlEvent::TelemetryUpdated {
                        peer,
                        telemetry,
                        updated_at_ms,
                    } => {
                        if !telemetry.lan_macs.is_empty() {
                            trust_ctrl.note_lan_macs(&peer, &telemetry.lan_macs);
                        }
                        let dto = PeerTelemetry::from_wire(&telemetry, updated_at_ms);
                        node_ctrl.set_peer_telemetry(peer, Some(dto.clone()));
                        ui_ctrl.push(UiEvent::TelemetryUpdated {
                            device: peer,
                            telemetry: dto,
                        });
                    }
                    ControlEvent::TelemetryCleared { peer } => {
                        node_ctrl.set_peer_telemetry(peer, None);
                    }
                    ControlEvent::Pinged { peer } => {
                        ui_ctrl.push(UiEvent::PeerPinged { device: peer });
                    }
                    ControlEvent::StateRequested { request, .. } => {
                        let cmd = match request {
                            StateRequest::Pause => StateCommand::Pause,
                            StateRequest::Resume => StateCommand::Resume,
                        };
                        node_ctrl.set_state(cmd);
                    }
                }
            }
        });
    }

    {
        let mut rx = node.subscribe();
        let ui = services.events.clone();
        tokio::spawn(async move {
            while let Ok(ev) = rx.recv().await {
                match ev {
                    NodeEvent::StateChanged(s) => ui.push(UiEvent::StateChanged(s)),
                    NodeEvent::IncomingPairingRequest(req) => {
                        ui.push(UiEvent::IncomingPairingRequest(req));
                    }
                    _ => {}
                }
            }
        });
    }

    for c in &args.connect {
        let (addr, peer) = c
            .split_once('=')
            .ok_or_else(|| format!("expected ADDR=DEVICE_ID, got {c}"))?;
        let addr: SocketAddr = addr
            .parse()
            .map_err(|e| format!("bad address {addr}: {e}"))?;
        let peer =
            DeviceId::from_base32(peer).ok_or_else(|| format!("invalid device id {peer}"))?;
        if node.trust().get(&peer).is_none() {
            warn!(%peer, "--connect ignored: the device is not paired");
            continue;
        }
        node.dial(addr, peer);
    }

    if let Some(screens) = screens_source {
        // Monitors come and go (hot-plug, resolution); keep the shared layout current.
        let node = node.clone();
        tokio::spawn(async move {
            let mut last = screens.screens();
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                let now = screens.screens();
                if now != last {
                    info!(count = now.len(), "monitors changed");
                    node.set_screens(now.clone());
                    last = now;
                }
            }
        });
    }

    {
        // ADR-0016 + instant discovery refresh on network change (<= 2 s):
        // watch both gateway/subnet fingerprint and local physical LAN IPv4 addresses.
        let node = node.clone();
        tokio::spawn(async move {
            let mut prev_snapshot: Option<(Option<[u8; 32]>, Vec<std::net::Ipv4Addr>)> = None;
            loop {
                let snapshot = tokio::task::spawn_blocking(|| {
                    let fp = bridge_platform::network::current_network().map(|n| {
                        let d = ring::digest::digest(&ring::digest::SHA256, &n.identity_bytes());
                        let mut fp = [0u8; 32];
                        fp.copy_from_slice(d.as_ref());
                        fp
                    });
                    let ips = bridge_discovery::local_lan_ipv4s();
                    (fp, ips)
                })
                .await
                .ok();
                if let Some((fp, ips)) = snapshot {
                    node.network_seen(fp);
                    let changed = prev_snapshot
                        .as_ref()
                        .is_some_and(|prev| prev.0 != fp || prev.1 != ips);
                    if changed {
                        info!(lan_ips = ?ips, "network changed; refreshing LAN discovery");
                        node.on_network_changed();
                    }
                    prev_snapshot = Some((fp, ips));
                }
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        });
    }

    let shutdown = Arc::new(Notify::new());
    let server = IpcServer::bind(&endpoint).map_err(|e| format!("ipc endpoint {endpoint}: {e}"))?;
    let events_tx = services.events.sender();
    tokio::spawn(server.serve_with_events(
        ipc_handler(node.clone(), shutdown.clone(), services),
        events_tx,
    ));

    tokio::select! {
        _ = shutdown.notified() => info!("shutdown requested over ipc"),
        _ = tokio::signal::ctrl_c() => info!("interrupted"),
    }
    node.shutdown().await;
    Ok(())
}

fn wire_router_events(feature: InputFeature, services: &Services) -> InputFeature {
    let (files_events, ui) = (services.files.clone(), services.events.clone());
    feature.on_router_event(Arc::new(move |e| {
        let ev = match e {
            RouterEvent::Entered { peer } => {
                if let Some(h) = &files_events {
                    h.cursor(CursorEvent::Entered(*peer));
                }
                UiEvent::Entered { device: *peer }
            }
            RouterEvent::Returned { .. } => {
                if let Some(h) = &files_events {
                    h.cursor(CursorEvent::Returned);
                }
                UiEvent::Returned
            }
            RouterEvent::Locked(on) => UiEvent::Locked(*on),
            RouterEvent::Shake { device } => UiEvent::Shake { device: *device },
        };
        ui.push(ev);
    }))
}

/// Dragging files across edges needs both the OS drag services and the input router.
fn with_drag(files: FilesFeature, input: &InputFeature) -> (FilesFeature, bool) {
    let control = input.control();
    let set_drag_active = Arc::new(move |on| control.set_drag_active(on));
    match bridge_platform::native_drag() {
        Ok((source, target)) => (
            files.with_drag(DragWiring {
                source,
                target: Some(target),
                set_drag_active,
            }),
            true,
        ),
        Err(e) => {
            warn!("dragging files across devices is unavailable: {e}; dropped files are saved");
            (files, false)
        }
    }
}

fn host_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .or_else(|| {
            std::fs::read_to_string("/etc/hostname")
                .ok()
                .map(|s| s.trim().to_owned())
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Bridge device".to_owned())
}
