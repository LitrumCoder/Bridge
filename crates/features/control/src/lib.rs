//! Fleet control feature (`FeatureId::CONTROL`):
//! - Collects and broadcasts local [`DeviceTelemetry`] periodically (every 5–10 s) and
//!   immediately whenever significant state changes (battery, charging, volume, mute, lock).
//! - Receives telemetry from any paired peer (no `PermissionId::CONTROL` required).
//! - Executes incoming [`ControlCommand`] strictly when the sender has been granted
//!   `PermissionId::CONTROL`; otherwise replies immediately with
//!   `ControlResult { req_id, ok: false, message: "permission denied" }`.
//! - Routes outgoing commands by `(PeerId, req_id)` to async callers via [`ControlHandle`].

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bridge_core::{
    Feature, FeatureCx, FeatureError, FeatureInfo, LocalPost, Micros, PeerDownReason, PeerId,
};
use bridge_platform::{ControlError, DeviceController, LocalTelemetry};
use bridge_protocol::fleet::{
    ControlCommand, ControlResult, DeviceTelemetry, FleetMessage, MAX_APP_VERSION_LEN,
    MAX_LAN_MACS, MAX_NETWORK_NAME_LEN, StateRequest,
};
use bridge_protocol::{BoundedString, BoundedVec, ChannelClass, FeatureId, PermissionId, Validate};
use tokio::sync::oneshot;
use tracing::{debug, warn};

#[derive(Clone, Debug)]
pub struct ControlConfig {
    pub app_version: String,
    /// How often the local controller is sampled for state changes.
    pub poll_interval: Duration,
    /// Periodic telemetry heartbeat interval even when nothing changed (5–10 s).
    pub broadcast_interval: Duration,
    /// Timeout waiting for a remote `ControlResult`.
    pub command_timeout: Duration,
}

impl Default for ControlConfig {
    fn default() -> Self {
        Self {
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            poll_interval: Duration::from_secs(2),
            broadcast_interval: Duration::from_secs(8),
            command_timeout: Duration::from_secs(10),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerTelemetrySnapshot {
    pub telemetry: DeviceTelemetry,
    pub updated_at_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControlEvent {
    TelemetryUpdated {
        peer: PeerId,
        telemetry: DeviceTelemetry,
        updated_at_ms: u64,
    },
    TelemetryCleared {
        peer: PeerId,
    },
    Pinged {
        peer: PeerId,
    },
    StateRequested {
        peer: PeerId,
        request: StateRequest,
    },
}

pub type ControlListener = Arc<dyn Fn(ControlEvent) + Send + Sync>;

enum CollectorCmd {
    Refresh,
    Stop,
}

enum Local {
    Sampled(LocalTelemetry),
    SendCommand {
        peer: PeerId,
        req_id: u64,
        command: ControlCommand,
        reply: oneshot::Sender<ControlResult>,
    },
    CommandDone {
        peer: PeerId,
        result: ControlResult,
    },
    CancelPending {
        peer: PeerId,
        req_id: u64,
    },
}

type TelemetryMap = Arc<Mutex<HashMap<PeerId, PeerTelemetrySnapshot>>>;

/// Cloneable handle used by the daemon IPC API and tests to query peer telemetry
/// and send remote control commands.
#[derive(Clone)]
pub struct ControlHandle {
    post: LocalPost,
    collector: Sender<CollectorCmd>,
    telemetry: TelemetryMap,
    next_req_id: Arc<AtomicU64>,
    timeout: Duration,
}

impl ControlHandle {
    /// Sends a validated [`ControlCommand`] to `peer` and awaits its [`ControlResult`].
    pub async fn send_command(
        &self,
        peer: PeerId,
        command: ControlCommand,
    ) -> Result<ControlResult, String> {
        command.validate().map_err(|e| e.to_string())?;
        let req_id = self.next_req_id.fetch_add(1, Ordering::Relaxed);
        let (reply, rx) = oneshot::channel();
        (self.post)(Box::new(Local::SendCommand {
            peer,
            req_id,
            command,
            reply,
        }));
        match tokio::time::timeout(self.timeout, rx).await {
            Ok(Ok(result)) => Ok(result),
            Ok(Err(_)) => Err("control feature stopped before reply arrived".into()),
            Err(_) => {
                (self.post)(Box::new(Local::CancelPending { peer, req_id }));
                Err("control command timed out".into())
            }
        }
    }

    pub fn telemetry(&self, peer: &PeerId) -> Option<PeerTelemetrySnapshot> {
        self.telemetry
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(peer)
            .cloned()
    }

    pub fn all_telemetry(&self) -> HashMap<PeerId, PeerTelemetrySnapshot> {
        self.telemetry
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Triggers an immediate local telemetry sample and broadcast if changed.
    pub fn refresh_telemetry(&self) {
        let _ = self.collector.send(CollectorCmd::Refresh);
    }
}

pub struct ControlFeature {
    controller: Arc<dyn DeviceController>,
    post: LocalPost,
    config: ControlConfig,
    collector: Sender<CollectorCmd>,
    telemetry: TelemetryMap,
    last_telemetry: Option<DeviceTelemetry>,
    last_broadcast: Option<Micros>,
    pending: HashMap<(PeerId, u64), oneshot::Sender<ControlResult>>,
    listener: Option<ControlListener>,
}

impl ControlFeature {
    pub fn new(
        controller: Arc<dyn DeviceController>,
        config: ControlConfig,
        post: LocalPost,
    ) -> (Self, ControlHandle) {
        let (collector_tx, collector_rx) = mpsc::channel();
        let poll_controller = controller.clone();
        let poll_post = post.clone();
        let poll_interval = config.poll_interval.max(Duration::from_millis(10));
        let _ = std::thread::Builder::new()
            .name("bridge-control-telemetry".into())
            .spawn(move || telemetry_loop(poll_controller, poll_post, poll_interval, collector_rx));

        let telemetry = TelemetryMap::default();
        let handle = ControlHandle {
            post: post.clone(),
            collector: collector_tx.clone(),
            telemetry: telemetry.clone(),
            next_req_id: Arc::new(AtomicU64::new(1)),
            timeout: config.command_timeout,
        };
        let feature = Self {
            controller,
            post,
            config,
            collector: collector_tx,
            telemetry,
            last_telemetry: None,
            last_broadcast: None,
            pending: HashMap::new(),
            listener: None,
        };
        (feature, handle)
    }

    pub fn on_event(mut self, listener: ControlListener) -> Self {
        self.listener = Some(listener);
        self
    }

    fn emit(&self, ev: ControlEvent) {
        if let Some(l) = &self.listener {
            l(ev);
        }
    }

    fn send(cx: &mut FeatureCx<'_>, peer: PeerId, msg: FleetMessage) {
        match msg.to_envelope() {
            Ok(env) => cx.send_encoded(peer, env.kind, env.payload),
            Err(e) => warn!("cannot encode fleet control message: {e}"),
        }
    }

    fn to_wire_telemetry(&self, local: LocalTelemetry) -> DeviceTelemetry {
        let mut macs = Vec::new();
        for mac in local.lan_macs {
            if mac != [0; 6] && mac != [0xff; 6] && !macs.contains(&mac) {
                macs.push(mac);
                if macs.len() >= MAX_LAN_MACS {
                    break;
                }
            }
        }
        DeviceTelemetry {
            battery_percent: local.battery_percent.map(|p| p.min(100)),
            battery_charging: local.battery_charging,
            volume: local.volume.map(|v| v.min(100)),
            muted: local.muted,
            screen_locked: local.screen_locked,
            active_network: local
                .active_network
                .filter(|s| !s.is_empty())
                .map(|s| BoundedString::<MAX_NETWORK_NAME_LEN>::truncating(&s)),
            app_version: BoundedString::<MAX_APP_VERSION_LEN>::truncating(&self.config.app_version),
            lan_macs: BoundedVec::try_from_vec(macs).unwrap_or_default(),
            capabilities: local.capabilities,
        }
    }

    fn on_sampled(&mut self, cx: &mut FeatureCx<'_>, local: LocalTelemetry) {
        let next = self.to_wire_telemetry(local);
        let changed = self.last_telemetry.as_ref() != Some(&next);
        let heartbeat_due = self
            .last_broadcast
            .is_none_or(|t| cx.now().saturating_sub(t) >= self.config.broadcast_interval);
        self.last_telemetry = Some(next.clone());
        if !changed && !heartbeat_due {
            return;
        }
        let peers: Vec<PeerId> = cx.peers().iter().map(|p| p.id).collect();
        if peers.is_empty() {
            return;
        }
        self.last_broadcast = Some(cx.now());
        let msg = FleetMessage::Telemetry(next);
        for peer in peers {
            Self::send(cx, peer, msg.clone());
        }
    }

    fn handle_telemetry(&mut self, peer: PeerId, telemetry: DeviceTelemetry) {
        let updated_at_ms = unix_now_ms();
        self.telemetry
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(
                peer,
                PeerTelemetrySnapshot {
                    telemetry: telemetry.clone(),
                    updated_at_ms,
                },
            );
        self.emit(ControlEvent::TelemetryUpdated {
            peer,
            telemetry,
            updated_at_ms,
        });
    }

    fn handle_command(
        &mut self,
        cx: &mut FeatureCx<'_>,
        peer: PeerId,
        req_id: u64,
        command: ControlCommand,
    ) {
        if !cx.peer_granted(&peer, PermissionId::CONTROL) {
            debug!(%peer, req_id, "rejecting control command: missing PermissionId::CONTROL");
            Self::send(
                cx,
                peer,
                ControlResult {
                    req_id,
                    ok: false,
                    message: BoundedString::truncating("permission denied"),
                }
                .into(),
            );
            return;
        }
        if let Err(e) = command.validate() {
            Self::send(
                cx,
                peer,
                ControlResult {
                    req_id,
                    ok: false,
                    message: BoundedString::truncating(&e.to_string()),
                }
                .into(),
            );
            return;
        }

        match command {
            ControlCommand::RequestState(request) => {
                self.emit(ControlEvent::StateRequested { peer, request });
                Self::send(
                    cx,
                    peer,
                    ControlResult {
                        req_id,
                        ok: true,
                        message: BoundedString::truncating("ok"),
                    }
                    .into(),
                );
            }
            ControlCommand::PingDevice => {
                self.emit(ControlEvent::Pinged { peer });
                self.spawn_command(cx, peer, req_id, ControlCommand::PingDevice);
            }
            other => {
                self.spawn_command(cx, peer, req_id, other);
            }
        }
    }

    fn spawn_command(
        &self,
        cx: &mut FeatureCx<'_>,
        peer: PeerId,
        req_id: u64,
        command: ControlCommand,
    ) {
        let controller = self.controller.clone();
        let post = self.post.clone();
        let collector = self.collector.clone();
        let should_refresh = matches!(
            command,
            ControlCommand::SetVolume(_) | ControlCommand::SetMute(_) | ControlCommand::LockScreen
        );
        let spawned = std::thread::Builder::new()
            .name("bridge-control-exec".into())
            .spawn(move || {
                let outcome = execute_command(controller.as_ref(), &command);
                let result = match outcome {
                    Ok(msg) => ControlResult {
                        req_id,
                        ok: true,
                        message: BoundedString::truncating(msg),
                    },
                    Err(e) => ControlResult {
                        req_id,
                        ok: false,
                        message: BoundedString::truncating(&e.to_string()),
                    },
                };
                post(Box::new(Local::CommandDone { peer, result }));
                if should_refresh {
                    let _ = collector.send(CollectorCmd::Refresh);
                }
            });
        if spawned.is_err() {
            Self::send(
                cx,
                peer,
                ControlResult {
                    req_id,
                    ok: false,
                    message: BoundedString::truncating("cannot spawn control worker"),
                }
                .into(),
            );
        }
    }

    fn handle_result(&mut self, peer: PeerId, result: ControlResult) {
        if let Some(reply) = self.pending.remove(&(peer, result.req_id)) {
            let _ = reply.send(result);
        }
    }
}

fn execute_command(
    controller: &dyn DeviceController,
    command: &ControlCommand,
) -> Result<&'static str, ControlError> {
    match command {
        ControlCommand::SetVolume(v) => {
            controller.set_volume(*v)?;
            Ok("ok")
        }
        ControlCommand::SetMute(m) => {
            controller.set_mute(*m)?;
            Ok("ok")
        }
        ControlCommand::Media(action) => {
            controller.media_action(*action)?;
            Ok("ok")
        }
        ControlCommand::LockScreen => {
            controller.lock_screen()?;
            Ok("ok")
        }
        ControlCommand::Sleep => {
            controller.sleep()?;
            Ok("ok")
        }
        ControlCommand::DisplayOff => {
            controller.display_off()?;
            Ok("ok")
        }
        ControlCommand::OpenUrl(url) => {
            controller.open_url(url.as_str())?;
            Ok("ok")
        }
        ControlCommand::PingDevice => {
            controller.ping()?;
            Ok("pong")
        }
        ControlCommand::RequestState(_) => Ok("ok"),
    }
}

fn telemetry_loop(
    controller: Arc<dyn DeviceController>,
    post: LocalPost,
    interval: Duration,
    rx: mpsc::Receiver<CollectorCmd>,
) {
    post(Box::new(Local::Sampled(controller.collect_telemetry())));
    loop {
        match rx.recv_timeout(interval) {
            Ok(CollectorCmd::Refresh) | Err(RecvTimeoutError::Timeout) => {
                post(Box::new(Local::Sampled(controller.collect_telemetry())));
            }
            Ok(CollectorCmd::Stop) | Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl Feature for ControlFeature {
    fn info(&self) -> FeatureInfo {
        FeatureInfo {
            id: FeatureId::CONTROL,
            name: "control",
            versions: 1..=1,
            channel: ChannelClass::Control,
            // Telemetry and ControlResult must flow between all paired peers; incoming
            // ControlCommand enforces PermissionId::CONTROL explicitly in `handle_command`.
            permission: None,
        }
    }

    fn on_peer_up(&mut self, cx: &mut FeatureCx<'_>, peer: PeerId, _version: u16) {
        if let Some(t) = self.last_telemetry.clone() {
            Self::send(cx, peer, FleetMessage::Telemetry(t));
        } else {
            let _ = self.collector.send(CollectorCmd::Refresh);
        }
    }

    fn on_peer_down(&mut self, _cx: &mut FeatureCx<'_>, peer: PeerId, _reason: PeerDownReason) {
        self.telemetry
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&peer);
        self.emit(ControlEvent::TelemetryCleared { peer });

        let gone: Vec<(PeerId, u64)> = self
            .pending
            .keys()
            .filter(|(p, _)| *p == peer)
            .copied()
            .collect();
        for key in gone {
            if let Some(reply) = self.pending.remove(&key) {
                let _ = reply.send(ControlResult {
                    req_id: key.1,
                    ok: false,
                    message: BoundedString::truncating("peer disconnected"),
                });
            }
        }
    }

    fn on_message(
        &mut self,
        cx: &mut FeatureCx<'_>,
        peer: PeerId,
        kind: u16,
        payload: &[u8],
    ) -> Result<(), FeatureError> {
        match FleetMessage::decode(kind, payload)? {
            FleetMessage::Telemetry(t) => self.handle_telemetry(peer, t),
            FleetMessage::Command { req_id, command } => {
                self.handle_command(cx, peer, req_id, command)
            }
            FleetMessage::Result(r) => self.handle_result(peer, r),
        }
        Ok(())
    }

    fn on_local(&mut self, cx: &mut FeatureCx<'_>, event: Box<dyn std::any::Any + Send>) {
        let Ok(event) = event.downcast::<Local>() else {
            return;
        };
        match *event {
            Local::Sampled(local) => self.on_sampled(cx, local),
            Local::SendCommand {
                peer,
                req_id,
                command,
                reply,
            } => {
                if cx.peer(&peer).is_none() {
                    let _ = reply.send(ControlResult {
                        req_id,
                        ok: false,
                        message: BoundedString::truncating("peer is offline or unsupported"),
                    });
                    return;
                }
                self.pending.insert((peer, req_id), reply);
                Self::send(cx, peer, FleetMessage::Command { req_id, command });
            }
            Local::CommandDone { peer, result } => {
                Self::send(cx, peer, FleetMessage::Result(result));
            }
            Local::CancelPending { peer, req_id } => {
                self.pending.remove(&(peer, req_id));
            }
        }
    }
}

impl Drop for ControlFeature {
    fn drop(&mut self) {
        let _ = self.collector.send(CollectorCmd::Stop);
        for ((_, req_id), reply) in self.pending.drain() {
            let _ = reply.send(ControlResult {
                req_id,
                ok: false,
                message: BoundedString::truncating("control feature stopped"),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bridge_core::{
        Action, ConnId, ConnectInfo, Core, CoreConfig, Entropy, FeatureRegistry, Role,
    };
    use bridge_platform::device_control::{MockControlAction, MockDeviceController};
    use bridge_protocol::fleet::MediaAction;
    use bridge_protocol::{DeviceId, PROTOCOL_VERSION, Platform, SessionToken};
    use tokio::sync::mpsc as tokio_mpsc;

    struct FixedEntropy(u8);
    impl Entropy for FixedEntropy {
        fn fill(&mut self, buf: &mut [u8]) {
            for b in buf {
                self.0 = self.0.wrapping_add(1);
                *b = self.0;
            }
        }
    }

    struct Rig {
        core: Core,
        id: DeviceId,
        mock: Arc<MockDeviceController>,
        handle: ControlHandle,
        events: Arc<Mutex<Vec<ControlEvent>>>,
        local_rx: tokio_mpsc::UnboundedReceiver<Box<dyn std::any::Any + Send>>,
    }

    fn make_rig(byte: u8, name: &str) -> Rig {
        let id = DeviceId([byte; 32]);
        let mock = Arc::new(MockDeviceController::new());
        let (local_tx, local_rx) = tokio_mpsc::unbounded_channel();
        let post: LocalPost = Arc::new(move |ev| {
            let _ = local_tx.send(ev);
        });
        let cfg = ControlConfig {
            app_version: "0.2.0-test".into(),
            poll_interval: Duration::from_secs(60),
            broadcast_interval: Duration::from_secs(8),
            command_timeout: Duration::from_secs(2),
        };
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev_sink = events.clone();
        let (feat, handle) = ControlFeature::new(mock.clone(), cfg, post);
        let feat = feat.on_event(Arc::new(move |ev| {
            ev_sink.lock().unwrap_or_else(|p| p.into_inner()).push(ev);
        }));
        let mut reg = FeatureRegistry::new();
        reg.register(Box::new(feat)).expect("register");
        let core = Core::new(
            CoreConfig {
                device_id: id,
                name: name.into(),
                platform: Platform::WINDOWS,
                app_version: "0.2.0".into(),
                protocol: PROTOCOL_VERSION,
                default_grants: vec![PermissionId::CONTROL],
            },
            reg,
            Box::new(FixedEntropy(byte)),
        );
        Rig {
            core,
            id,
            mock,
            handle,
            events,
            local_rx,
        }
    }

    fn pump(a: &mut Rig, b: &mut Rig, now: Micros) {
        for _ in 0..32 {
            let mut moved = false;
            while let Ok(ev) = a.local_rx.try_recv() {
                a.core.handle_local(now, FeatureId::CONTROL, ev);
                moved = true;
            }
            while let Ok(ev) = b.local_rx.try_recv() {
                b.core.handle_local(now, FeatureId::CONTROL, ev);
                moved = true;
            }
            while let Some(act) = a.core.poll_action() {
                moved = true;
                if let Action::Send {
                    channel, envelope, ..
                } = act
                {
                    b.core.handle_frame(now, ConnId(1), channel, &envelope);
                }
            }
            while let Some(act) = b.core.poll_action() {
                moved = true;
                if let Action::Send {
                    channel, envelope, ..
                } = act
                {
                    a.core.handle_frame(now, ConnId(1), channel, &envelope);
                }
            }
            if !moved {
                break;
            }
        }
    }

    fn connect(
        a: &mut Rig,
        b: &mut Rig,
        grants_a_to_b: Vec<PermissionId>,
        grants_b_to_a: Vec<PermissionId>,
    ) {
        a.core.handle_connected(
            Micros(100),
            ConnectInfo {
                conn: ConnId(1),
                role: Role::Initiator,
                peer: b.id,
                trusted: true,
                granted: grants_a_to_b,
                pair: None,
                session: SessionToken([1; 16]),
            },
        );
        b.core.handle_connected(
            Micros(100),
            ConnectInfo {
                conn: ConnId(1),
                role: Role::Responder,
                peer: a.id,
                trusted: true,
                granted: grants_b_to_a,
                pair: None,
                session: SessionToken([2; 16]),
            },
        );
        pump(a, b, Micros(100));
    }

    #[tokio::test]
    async fn permission_denied_rejects_command_but_allows_telemetry() {
        let mut a = make_rig(1, "A");
        let mut b = make_rig(2, "B");
        // B does NOT grant PermissionId::CONTROL to A.
        connect(&mut a, &mut b, vec![PermissionId::CONTROL], vec![]);

        // Wait briefly for initial telemetry samples from collector threads.
        tokio::time::sleep(Duration::from_millis(40)).await;
        pump(&mut a, &mut b, Micros(200));

        // B still receives A's telemetry despite not granting CONTROL permission.
        assert!(b.handle.telemetry(&a.id).is_some());
        assert!(a.handle.telemetry(&b.id).is_some());

        // A sends SetVolume(70) to B -> must be rejected with "permission denied".
        let h = a.handle.clone();
        let target = b.id;
        let fut =
            tokio::spawn(
                async move { h.send_command(target, ControlCommand::SetVolume(70)).await },
            );
        tokio::time::sleep(Duration::from_millis(20)).await;
        pump(&mut a, &mut b, Micros(300));
        let res = fut.await.expect("join").expect("result");
        assert!(!res.ok);
        assert_eq!(res.message.as_str(), "permission denied");
        assert!(b.mock.actions().is_empty());
    }

    #[tokio::test]
    async fn req_id_routing_open_url_filtering_and_telemetry_updates() {
        let mut a = make_rig(3, "A");
        let mut b = make_rig(4, "B");
        connect(
            &mut a,
            &mut b,
            vec![PermissionId::CONTROL],
            vec![PermissionId::CONTROL],
        );

        // Invalid OpenUrl is rejected before reaching the peer.
        assert!(
            a.handle
                .send_command(
                    b.id,
                    ControlCommand::OpenUrl(BoundedString::truncating("javascript:alert(1)"))
                )
                .await
                .is_err()
        );
        assert!(
            a.handle
                .send_command(
                    b.id,
                    ControlCommand::OpenUrl(BoundedString::truncating("file:///etc/passwd"))
                )
                .await
                .is_err()
        );

        // Send two commands concurrently and verify req_id routing.
        let h1 = a.handle.clone();
        let h2 = a.handle.clone();
        let bid = b.id;
        let f1 = tokio::spawn(async move {
            h1.send_command(bid, ControlCommand::Media(MediaAction::PlayPause))
                .await
        });
        let f2 = tokio::spawn(async move {
            h2.send_command(
                bid,
                ControlCommand::OpenUrl(BoundedString::truncating("https://example.com")),
            )
            .await
        });

        for step in 0..20 {
            tokio::time::sleep(Duration::from_millis(15)).await;
            pump(&mut a, &mut b, Micros(1_000 + step * 100));
            if f1.is_finished() && f2.is_finished() {
                break;
            }
        }
        let r1 = f1.await.expect("join 1").expect("r1");
        let r2 = f2.await.expect("join 2").expect("r2");
        assert!(r1.ok);
        assert!(r2.ok);
        assert_ne!(r1.req_id, r2.req_id);
        let actions = b.mock.actions();
        assert!(actions.contains(&MockControlAction::Media(MediaAction::PlayPause)));
        assert!(actions.contains(&MockControlAction::OpenUrl("https://example.com".into())));

        // Significant telemetry change broadcasts immediately upon refresh.
        b.mock.update_telemetry(|t| {
            t.battery_percent = Some(33);
            t.battery_charging = true;
            t.lan_macs = vec![[0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0x99]];
        });
        b.handle.refresh_telemetry();
        tokio::time::sleep(Duration::from_millis(30)).await;
        pump(&mut a, &mut b, Micros(5_000));
        let snap = a.handle.telemetry(&b.id).expect("updated telemetry");
        assert_eq!(snap.telemetry.battery_percent, Some(33));
        assert!(snap.telemetry.battery_charging);
        assert_eq!(
            &*snap.telemetry.lan_macs,
            &[[0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0x99]]
        );

        // PingDevice emits ControlEvent::Pinged and returns pong.
        let h3 = a.handle.clone();
        let f3 =
            tokio::spawn(async move { h3.send_command(bid, ControlCommand::PingDevice).await });
        for step in 0..20 {
            tokio::time::sleep(Duration::from_millis(15)).await;
            pump(&mut a, &mut b, Micros(10_000 + step * 100));
            if f3.is_finished() {
                break;
            }
        }
        let r3 = f3.await.expect("join 3").expect("r3");
        assert!(r3.ok);
        assert_eq!(r3.message.as_str(), "pong");
        assert!(
            b.events
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .contains(&ControlEvent::Pinged { peer: a.id })
        );
    }
}
