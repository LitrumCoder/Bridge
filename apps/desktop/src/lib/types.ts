// The daemon's IPC types as serde_json shows them (crates/ipc/src/lib.rs, status.rs).

export type DeviceId = number[];
export type DeviceState = 'Connected' | 'Paused' | 'Left';

export interface RectMm {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface ScreenPlacement {
  device: DeviceId;
  screen: number;
  px_width: number;
  px_height: number;
  origin_x: number;
  origin_y: number;
  scale_permille: number;
  rect_mm: RectMm;
}

export interface LayoutUpdate {
  version: { counter: number; device: DeviceId };
  screens: ScreenPlacement[];
}

export interface PeerStatus {
  id: DeviceId;
  name: string;
  platform: number;
  app_version: string;
  rtt_us: number | null;
  clock_offset_us: number | null;
  state: DeviceState;
}

export interface NodeStatus {
  device_id: DeviceId;
  name: string;
  listen: string;
  state: DeviceState;
  peers: PeerStatus[];
  layout: LayoutUpdate | null;
  network_profile: string | null;
}

export interface DeviceEntry {
  id: DeviceId;
  name: string | null;
  connected: boolean;
  granted: number[];
  last_seen: number | null;
}

export interface NearbyEntry {
  id: DeviceId;
  name: string | null;
  addrs: string[];
  paired: boolean;
}

export interface TransferEntry {
  id: string;
  device: DeviceId;
  outgoing: boolean;
  items: number;
  bytes: number;
  done_bytes: number;
  state: string;
  names: string[];
}

export interface ProfileEntry {
  name: string;
  networks: number;
  auto_join: boolean;
  current: boolean;
}

export interface MidiStreamEntry {
  device: DeviceId;
  port: number;
  to_instrument: boolean;
  events: number;
  late: number;
  min_transit_us: number;
  buffer_us: number;
}

export interface MidiPortInfo {
  name: string;
  is_input: boolean;
  shared: boolean;
}

export interface LogEntry {
  seq: number;
  timestamp_ms: number;
  level: string;
  target: string;
  message: string;
}

export interface HotkeySettings {
  lock: string;
  emergency: string;
  goto_prefix: string;
}

export interface DaemonSettings {
  autostart: boolean;
  hide_name: boolean;
  download_dir: string;
  confirm_incoming_files: boolean;
  swap_ctrl_cmd: boolean;
  midi_buffer_ms: number;
  midi_adaptive: boolean;
  midi_allowed_ports: string[];
  hotkeys: HotkeySettings;
}

export type UpdateState =
  | { kind: 'idle' }
  | { kind: 'checking' }
  | { kind: 'upToDate'; current: string }
  | { kind: 'downloading'; version: string; asset: string; downloaded: number; total: number | null; notes: string; html_url: string }
  | { kind: 'ready'; version: string; asset: string; file_path: string; sha256: string; notes: string; html_url: string }
  | { kind: 'error'; message: string };

export interface PlatformCaps {
  os: string;
  session: string;
  input_capture: boolean;
  input_inject: boolean;
  clipboard: boolean;
  drag: boolean;
  midi: boolean;
  hotkey_fallback_needed: boolean;
  notes: string[];
}

export type FallbackInput =
  | { Motion: { dx: number; dy: number } }
  | { Key: { usage: number; down: boolean; repeat: boolean } }
  | { Button: { button: number; down: boolean } }
  | { Wheel: { dx: number; dy: number } };

export type UiEvent =
  | { Entered: { device: DeviceId } }
  | 'Returned'
  | { Locked: boolean }
  | { Shake: { device: DeviceId } }
  | { IncomingTransfer: { id: string; device: DeviceId; items: number; bytes: number; names: string[] } }
  | { TransferUpdated: TransferEntry }
  | { Log: LogEntry }
  | { StateChanged: DeviceState };

export type PairTarget = { Nearby: string } | { Address: string } | { Uri: string };

export type Request =
  | 'Status'
  | 'Devices'
  | 'Nearby'
  | 'OpenPairing'
  | 'ClosePairing'
  | 'Shutdown'
  | 'Transfers'
  | 'Pause'
  | 'Resume'
  | 'Leave'
  | 'Rejoin'
  | 'Profiles'
  | 'MidiStreams'
  | 'MidiPorts'
  | 'GetSettings'
  | 'Capabilities'
  | { Pair: { target: PairTarget; code: string } }
  | { Unpair: { device: string } }
  | { SetPermissions: { device: string; granted: number[] } }
  | { Send: { device: string; paths: string[] } }
  | { CancelTransfer: { id: string } }
  | { AcceptTransfer: { id: string } }
  | { DeclineTransfer: { id: string } }
  | { SaveProfile: { name: string; auto_join: boolean } }
  | { ForgetProfile: { name: string } }
  | { SetLayout: { screens: ScreenPlacement[] } }
  | { Events: { since: number } }
  | { Logs: { since: number } }
  | { UpdateSettings: DaemonSettings }
  | { SwitchToDevice: { device: string | null } }
  | { InjectFallback: FallbackInput };

export type Response =
  | 'Ok'
  | 'Subscribed'
  | { Status: NodeStatus }
  | { Devices: DeviceEntry[] }
  | { Nearby: NearbyEntry[] }
  | { PairingInvite: { code: string; qr_uri: string; expires_secs: number } }
  | { Paired: { device: DeviceId } }
  | { Error: string }
  | { Transfer: { id: string } }
  | { Transfers: TransferEntry[] }
  | { Profiles: ProfileEntry[] }
  | { Midi: MidiStreamEntry[] }
  | { MidiPorts: MidiPortInfo[] }
  | { Events: { next: number; events: UiEvent[] } }
  | { Event: UiEvent }
  | { Logs: { next: number; entries: LogEntry[] } }
  | { Settings: DaemonSettings }
  | { Capabilities: PlatformCaps };

/** Permission ids (PermissionId in the protocol crate). */
export const PERMISSIONS = { input: 1, files: 2, clipboard: 3, midi: 4 } as const;
