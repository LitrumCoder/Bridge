// The daemon's IPC types as serde_json shows them (crates/ipc/src/*.rs, updater.rs).

export type DeviceId = number[];
export type DeviceState = 'Connected' | 'Paused' | 'Left';

export const PLATFORMS = {
  unknown: 0,
  windows: 1,
  macos: 2,
  linux: 3,
  android: 4,
} as const;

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

export interface ControlCapabilitiesDto {
  volume: boolean;
  media: boolean;
  lock_screen: boolean;
  sleep: boolean;
  display_off: boolean;
  open_url: boolean;
  ping: boolean;
  battery: boolean;
  wake_on_lan: boolean;
}

export interface PeerTelemetry {
  battery_percent: number | null;
  battery_charging: boolean;
  volume: number | null;
  muted: boolean;
  screen_locked: boolean | null;
  active_network: string | null;
  app_version: string;
  lan_macs: string[];
  capabilities: ControlCapabilitiesDto;
  updated_at_ms: number;
}

export type MediaActionDto = 'PlayPause' | 'Next' | 'Prev' | 'Stop';

export type ControlCommandDto =
  | { SetVolume: number }
  | { SetMute: boolean }
  | { Media: MediaActionDto }
  | 'LockScreen'
  | 'Sleep'
  | 'DisplayOff'
  | { OpenUrl: string }
  | 'PingDevice'
  | 'Pause'
  | 'Resume';

export interface ControlResultDto {
  req_id: number;
  ok: boolean;
  message: string;
}

export interface ClipboardHistoryEntry {
  id: number;
  text: string;
  source: DeviceId | null;
  source_name: string;
  timestamp_ms: number;
}

export type DiagnosticSeverity = 'Info' | 'Warning' | 'Error';
export type NetworkProfileKind = 'Private' | 'Public' | 'Domain' | 'Unknown';

export interface InterfaceDiag {
  name: string;
  ip: string;
  prefix_len: number | null;
  kind: string;
  is_up: boolean;
  is_p2p: boolean;
  selected: boolean;
}

export interface DiagnosticIssue {
  code: string;
  severity: DiagnosticSeverity;
  title: string;
  detail: string;
  recommendation: string;
  auto_fixable: boolean;
}

export interface FirewallStatus {
  checked: boolean;
  bridged_rule_present: boolean;
  udp_47800_allowed: boolean;
  udp_47801_allowed: boolean;
  detail: string;
}

export interface NetworkDiagnosis {
  os: string;
  session: string;
  selected_lan_ip: string | null;
  advertised_addrs: string[];
  interfaces: InterfaceDiag[];
  network_profile: NetworkProfileKind;
  firewall: FirewallStatus;
  vpn_default_route: boolean;
  vpn_adapter_names: string[];
  mdns_active: boolean;
  udp_beacon_active: boolean;
  udp_beacon_port: number;
  quic_port: number;
  platform_permissions_ok: boolean;
  platform_permission_detail: string;
  issues: DiagnosticIssue[];
  can_auto_repair_windows: boolean;
}

export interface RepairResult {
  ok: boolean;
  message: string;
  actions_taken: string[];
  diagnosis_after: NetworkDiagnosis | null;
}

export interface IncomingPairRequest {
  device: DeviceId;
  fingerprint: string;
  sas: string;
  name: string;
  platform: string;
  addr: string | null;
  received_at: number;
  expires_secs: number;
}

export interface LicenseStatusDto {
  tier: string;
  active: boolean;
  holder: string | null;
  license_id: string | null;
  expires_at: number | null;
  trial_days_left: number;
  max_devices: number;
  fleet_control_enabled: boolean;
  advanced_midi_enabled: boolean;
  expired: boolean;
}

export interface PeerStatus {
  id: DeviceId;
  name: string;
  platform: number;
  app_version: string;
  rtt_us: number | null;
  clock_offset_us: number | null;
  state: DeviceState;
  telemetry?: PeerTelemetry | null;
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
  mac_addrs: string[];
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
  clipboard_history_enabled: boolean;
}

export type UpdateChannel = 'stable' | 'beta';

export type UpdateState =
  | { kind: 'idle' }
  | { kind: 'checking' }
  | { kind: 'upToDate'; current: string }
  | {
      kind: 'downloading';
      version: string;
      asset: string;
      downloaded: number;
      total: number | null;
      bytes_per_sec?: number | null;
      eta_secs?: number | null;
      notes: string;
      html_url: string;
    }
  | {
      kind: 'ready';
      version: string;
      asset: string;
      file_path: string;
      sha256: string;
      notes: string;
      html_url: string;
    }
  | { kind: 'installing'; version: string }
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
  | { StateChanged: DeviceState }
  | { PeerPinged: { device: DeviceId } }
  | { TelemetryUpdated: { device: DeviceId; telemetry: PeerTelemetry } }
  | { IncomingPairingRequest: IncomingPairRequest };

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
  | 'GetLicense'
  | 'ClearLicense'
  | 'ClipboardHistory'
  | 'ClearClipboardHistory'
  | 'DiagnoseNetwork'
  | 'RepairWindowsNetwork'
  | 'PendingPairingRequests'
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
  | { InjectFallback: FallbackInput }
  | { ActivateLicense: { key: string } }
  | { SendControl: { device: string; command: ControlCommandDto } }
  | { WakePeer: { device: string } }
  | { ReplayClipboardHistory: { id: number } }
  | { AcceptPairing: { device: string } }
  | { DeclinePairing: { device: string } };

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
  | { Capabilities: PlatformCaps }
  | { License: LicenseStatusDto }
  | { ControlResult: ControlResultDto }
  | { ClipboardHistory: ClipboardHistoryEntry[] }
  | { NetworkDiagnosis: NetworkDiagnosis }
  | { RepairResult: RepairResult }
  | { PendingPairingRequests: IncomingPairRequest[] };

/** Permission ids (PermissionId in the protocol crate). */
export const PERMISSIONS = {
  input: 1,
  files: 2,
  clipboard: 3,
  midi: 4,
  control: 5,
} as const;
