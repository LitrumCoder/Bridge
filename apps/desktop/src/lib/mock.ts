import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';

import { base32, fingerprint, sameId } from './base32';
import {
  PLATFORMS,
  type ClipboardHistoryEntry,
  type ControlCapabilitiesDto,
  type ControlCommandDto,
  type DaemonSettings,
  type DeviceEntry,
  type IncomingPairRequest,
  type LicenseStatusDto,
  type LogEntry,
  type MidiPortInfo,
  type NetworkDiagnosis,
  type NodeStatus,
  type PlatformCaps,
  type RepairResult,
  type Request,
  type Response,
  type ScreenPlacement,
  type TransferEntry,
  type UpdateChannel,
  type UpdateState,
} from './types';

// A rich mock daemon for `npm run build:mock`, Vitest, and Playwright tests.

const id = (n: number) => Array.from({ length: 32 }, (_, i) => (i === 0 ? n : i));
export const ME = id(1);
export const LAPTOP = id(2);
export const PHONE = id(3);
export const MACBOOK = id(5);
export const RENDER_BOX = id(6);
export const TABLET_REQ = id(7);

const fullCaps: ControlCapabilitiesDto = {
  volume: true,
  media: true,
  lock_screen: true,
  sleep: true,
  display_off: true,
  open_url: true,
  ping: true,
  battery: true,
  wake_on_lan: true,
};

function screen(device: number[], x: number, w: number, h: number): ScreenPlacement {
  return {
    device,
    screen: 0,
    px_width: Math.round(w * 4),
    px_height: Math.round(h * 4),
    origin_x: 0,
    origin_y: 0,
    scale_permille: 1000,
    rect_mm: { x, y: 0, w, h },
  };
}

export interface MockState {
  status: NodeStatus;
  devices: DeviceEntry[];
  transfers: TransferEntry[];
  profiles: { name: string; networks: number; auto_join: boolean; current: boolean }[];
  events: Response;
  logs: LogEntry[];
  settings: DaemonSettings;
  uiAutostart: boolean;
  autoUpdate: boolean;
  updateChannel: UpdateChannel;
  skippedVersion: string | null;
  updateState: UpdateState;
  midiPorts: MidiPortInfo[];
  caps: PlatformCaps;
  clipboardHistory: ClipboardHistoryEntry[];
  pendingPairings: IncomingPairRequest[];
  diagnosis: NetworkDiagnosis;
  license: LicenseStatusDto;
  controlSeq: number;
}

export function initialState(): MockState {
  const now = 1_735_000_000_000;
  return {
    status: {
      device_id: ME,
      name: 'desk',
      listen: '0.0.0.0:47800',
      state: 'Connected',
      peers: [
        {
          id: LAPTOP,
          name: 'laptop',
          platform: PLATFORMS.windows,
          app_version: '0.2.0',
          rtt_us: 900,
          clock_offset_us: 10,
          state: 'Connected',
          telemetry: {
            battery_percent: 82,
            battery_charging: true,
            volume: 64,
            muted: false,
            screen_locked: false,
            active_network: 'Studio-WiFi-5G',
            app_version: '0.2.0',
            lan_macs: ['00:1a:2b:3c:4d:5e'],
            capabilities: { ...fullCaps },
            updated_at_ms: now,
          },
        },
        {
          id: MACBOOK,
          name: 'studio-mac',
          platform: PLATFORMS.macos,
          app_version: '0.1.0',
          rtt_us: 2100,
          clock_offset_us: -18,
          state: 'Connected',
          telemetry: {
            battery_percent: 46,
            battery_charging: false,
            volume: 75,
            muted: false,
            screen_locked: false,
            active_network: 'Studio-WiFi-5G',
            app_version: '0.1.0',
            lan_macs: ['3c:22:fb:91:08:aa'],
            capabilities: { ...fullCaps },
            updated_at_ms: now - 3000,
          },
        },
        {
          id: PHONE,
          name: 'phone',
          platform: PLATFORMS.android,
          app_version: '0.2.0',
          rtt_us: 4800,
          clock_offset_us: 42,
          state: 'Connected',
          telemetry: {
            battery_percent: 91,
            battery_charging: false,
            volume: 50,
            muted: true,
            screen_locked: false,
            active_network: 'Studio-WiFi-5G',
            app_version: '0.2.0',
            lan_macs: [],
            capabilities: {
              ...fullCaps,
              lock_screen: false,
              sleep: false,
              display_off: false,
              wake_on_lan: false,
            },
            updated_at_ms: now - 5000,
          },
        },
      ],
      layout: {
        version: { counter: 3, device: ME },
        screens: [
          screen(ME, 0, 600, 340),
          screen(LAPTOP, 600, 300, 190),
          screen(MACBOOK, -340, 340, 220),
        ],
      },
      network_profile: 'Studio LAN',
    },
    devices: [
      {
        id: LAPTOP,
        name: 'laptop',
        connected: true,
        granted: [1, 2, 3, 5],
        last_seen: null,
        mac_addrs: ['00:1a:2b:3c:4d:5e'],
      },
      {
        id: MACBOOK,
        name: 'studio-mac',
        connected: true,
        granted: [1, 2, 3, 4, 5],
        last_seen: null,
        mac_addrs: ['3c:22:fb:91:08:aa'],
      },
      {
        id: PHONE,
        name: 'phone',
        connected: true,
        granted: [2, 3, 5],
        last_seen: 1_700_000_000,
        mac_addrs: [],
      },
      {
        id: RENDER_BOX,
        name: 'render-box',
        connected: false,
        granted: [1, 2, 5],
        last_seen: 1_734_995_000,
        mac_addrs: ['a4:bb:6d:12:34:56'],
      },
    ],
    transfers: [],
    profiles: [
      { name: 'Studio LAN', networks: 1, auto_join: true, current: true },
    ],
    events: { Events: { next: 1, events: [{ Entered: { device: LAPTOP } }] } },
    logs: [
      { seq: 1, timestamp_ms: 1_700_000_000_000, level: 'INFO', target: 'bridged', message: 'bridged started on 0.0.0.0:47800' },
      { seq: 2, timestamp_ms: 1_700_000_001_000, level: 'WARN', target: 'bridge_feature_midi', message: 'loopMIDI port check ok' },
    ],
    settings: {
      autostart: false,
      hide_name: false,
      download_dir: 'C:\\Users\\me\\Downloads\\Bridge',
      confirm_incoming_files: false,
      swap_ctrl_cmd: true,
      midi_buffer_ms: 3,
      midi_adaptive: false,
      midi_allowed_ports: [],
      hotkeys: {
        lock: 'Ctrl+Alt+L',
        emergency: 'Ctrl+Alt+Shift+Esc',
        goto_prefix: 'Ctrl+Alt+F1..F9',
      },
      clipboard_history_enabled: true,
    },
    uiAutostart: false,
    autoUpdate: true,
    updateChannel: 'stable',
    skippedVersion: null,
    updateState: { kind: 'idle' },
    midiPorts: [
      { name: 'Keystation 49', is_input: true, shared: true },
      { name: 'Synth Out', is_input: false, shared: true },
    ],
    caps: {
      os: 'windows',
      session: 'windows',
      input_capture: true,
      input_inject: true,
      clipboard: true,
      drag: true,
      midi: true,
      hotkey_fallback_needed: false,
      notes: [],
    },
    clipboardHistory: [
      {
        id: 3,
        text: 'https://github.com/LitrumCoder/Bridge/releases',
        source: MACBOOK,
        source_name: 'studio-mac',
        timestamp_ms: now - 15_000,
      },
      {
        id: 2,
        text: 'cargo test --workspace --locked',
        source: ME,
        source_name: 'desk',
        timestamp_ms: now - 120_000,
      },
      {
        id: 1,
        text: 'Studio Wi-Fi meeting at 15:30 — bring MIDI controller',
        source: PHONE,
        source_name: 'phone',
        timestamp_ms: now - 480_000,
      },
    ],
    pendingPairings: [
      {
        device: TABLET_REQ,
        fingerprint: fingerprint(TABLET_REQ),
        sas: 'K7M2-9P4Q',
        name: 'sketch-tab',
        platform: 'android',
        addr: '192.168.1.88:47800',
        received_at: now - 8_000,
        expires_secs: 112,
      },
    ],
    diagnosis: {
      os: 'windows',
      session: 'windows',
      selected_lan_ip: '192.168.1.42',
      advertised_addrs: ['192.168.1.42:47800'],
      interfaces: [
        {
          name: 'Ethernet',
          ip: '192.168.1.42',
          prefix_len: 24,
          kind: 'physical_lan',
          is_up: true,
          is_p2p: false,
          selected: true,
        },
        {
          name: 'WireGuard Tunnel',
          ip: '10.66.0.2',
          prefix_len: 32,
          kind: 'vpn',
          is_up: true,
          is_p2p: true,
          selected: false,
        },
        {
          name: 'Loopback Pseudo-Interface 1',
          ip: '127.0.0.1',
          prefix_len: 8,
          kind: 'loopback',
          is_up: true,
          is_p2p: false,
          selected: false,
        },
      ],
      network_profile: 'Public',
      firewall: {
        checked: true,
        bridged_rule_present: false,
        udp_47800_allowed: false,
        udp_47801_allowed: false,
        detail: 'Windows Firewall is blocking inbound UDP 47800/47801 on Public profile',
      },
      vpn_default_route: true,
      vpn_adapter_names: ['WireGuard Tunnel'],
      mdns_active: true,
      udp_beacon_active: true,
      udp_beacon_port: 47801,
      quic_port: 47800,
      platform_permissions_ok: true,
      platform_permission_detail: 'UIPI active: run elevated if controlling admin windows',
      issues: [
        {
          code: 'WIN_PUBLIC_PROFILE',
          severity: 'Warning',
          title: 'Windows network profile is set to Public',
          detail: 'Public networks block peer discovery and direct QUIC connections from other local devices.',
          recommendation: 'Switch the active adapter profile to Private and allow UDP 47800/47801 for bridged.exe.',
          auto_fixable: true,
        },
        {
          code: 'VPN_DETECTED',
          severity: 'Info',
          title: 'Active VPN tunnel detected (WireGuard Tunnel)',
          detail: 'Bridge pinned LAN traffic to 192.168.1.42, bypassing the VPN adapter automatically.',
          recommendation: 'No action needed unless your VPN client enforces strict LAN isolation.',
          auto_fixable: false,
        },
      ],
      can_auto_repair_windows: true,
    },
    license: {
      tier: 'trial',
      active: true,
      holder: 'Demo Studio',
      license_id: null,
      expires_at: null,
      trial_days_left: 14,
      max_devices: 0,
      fleet_control_enabled: true,
      advanced_midi_enabled: true,
      expired: false,
    },
    controlSeq: 0,
  };
}

function key(r: Request): string {
  return typeof r === 'string' ? r : (Object.keys(r)[0] ?? '');
}

function matchesDevice(devId: number[], query: string): boolean {
  return base32(devId) === query || fingerprint(devId) === query;
}

function applyControlMock(s: MockState, device: string, command: ControlCommandDto): string {
  const peer = s.status.peers.find((p) => matchesDevice(p.id, device));
  if (!peer) return 'Device is offline';
  const tel = peer.telemetry;
  if (typeof command === 'string') {
    if (command === 'LockScreen' && tel) {
      peer.telemetry = { ...tel, screen_locked: true };
      return 'Screen locked';
    }
    if (command === 'Sleep') return 'Sleep requested';
    if (command === 'DisplayOff') return 'Display turned off';
    if (command === 'PingDevice') return 'Ping chime sent';
    if (command === 'Pause') {
      peer.state = 'Paused';
      return 'Peer paused';
    }
    if (command === 'Resume') {
      peer.state = 'Connected';
      return 'Peer resumed';
    }
    return 'OK';
  }
  if ('SetVolume' in command) {
    if (tel) peer.telemetry = { ...tel, volume: command.SetVolume, muted: false };
    return `Volume set to ${command.SetVolume}%`;
  }
  if ('SetMute' in command) {
    if (tel) peer.telemetry = { ...tel, muted: command.SetMute };
    return command.SetMute ? 'Muted' : 'Unmuted';
  }
  if ('Media' in command) {
    return `Media ${command.Media} sent`;
  }
  if ('OpenUrl' in command) {
    return `Opened ${command.OpenUrl}`;
  }
  return 'OK';
}

export function applyWindowsRepairMock(s: MockState): RepairResult {
  s.diagnosis = {
    ...s.diagnosis,
    network_profile: 'Private',
    firewall: {
      checked: true,
      bridged_rule_present: true,
      udp_47800_allowed: true,
      udp_47801_allowed: true,
      detail: 'Firewall rules active for bridged.exe (UDP 47800, 47801)',
    },
    issues: s.diagnosis.issues.filter((i) => !i.auto_fixable),
    can_auto_repair_windows: false,
  };
  return {
    ok: true,
    message: 'Windows network profile and firewall rules repaired.',
    actions_taken: [
      'Switched Ethernet profile from Public to Private',
      'Added inbound UDP 47800 & 47801 rules for bridged.exe',
    ],
    diagnosis_after: s.diagnosis,
  };
}

export function handle(s: MockState, r: Request): Response {
  switch (key(r)) {
    case 'Status':
      return { Status: s.status };
    case 'Devices':
      return { Devices: s.devices };
    case 'Nearby':
      return { Nearby: [{ id: id(4), name: 'tv', addrs: ['192.168.1.9:47800'], paired: false }] };
    case 'Transfers':
      return { Transfers: s.transfers };
    case 'Profiles':
      return { Profiles: s.profiles };
    case 'MidiStreams':
      return { Midi: [{ device: LAPTOP, port: 0, to_instrument: false, events: 42, late: 0, min_transit_us: 700, buffer_us: 3000 }] };
    case 'MidiPorts':
      return { MidiPorts: s.midiPorts };
    case 'GetSettings':
      return { Settings: s.settings };
    case 'UpdateSettings': {
      const next = (r as { UpdateSettings: DaemonSettings }).UpdateSettings;
      s.settings = next;
      const allowed = next.midi_allowed_ports;
      s.midiPorts = s.midiPorts.map((p) => ({ ...p, shared: allowed.length === 0 || allowed.includes(p.name) }));
      return 'Ok';
    }
    case 'Capabilities':
      return { Capabilities: s.caps };
    case 'GetLicense':
      return { License: s.license };
    case 'ActivateLicense': {
      const licenseKey = (r as { ActivateLicense: { key: string } }).ActivateLicense.key.trim();
      if (!licenseKey.startsWith('BRIDGE-PRO-') && !licenseKey.startsWith('BRIDGE-TEAM-')) {
        return { Error: 'Invalid license signature or format' };
      }
      const isTeam = licenseKey.startsWith('BRIDGE-TEAM-');
      s.license = {
        tier: isTeam ? 'team' : 'pro',
        active: true,
        holder: isTeam ? 'Studio Team' : 'Bridge Pro User',
        license_id: licenseKey.slice(0, 18),
        expires_at: null,
        trial_days_left: 0,
        max_devices: 0,
        fleet_control_enabled: true,
        advanced_midi_enabled: true,
        expired: false,
      };
      return { License: s.license };
    }
    case 'ClearLicense': {
      s.license = {
        tier: 'free',
        active: false,
        holder: null,
        license_id: null,
        expires_at: null,
        trial_days_left: 0,
        max_devices: 2,
        fleet_control_enabled: false,
        advanced_midi_enabled: false,
        expired: false,
      };
      return { License: s.license };
    }
    case 'ClipboardHistory':
      return { ClipboardHistory: s.settings.clipboard_history_enabled ? s.clipboardHistory : [] };
    case 'ReplayClipboardHistory':
      return 'Ok';
    case 'ClearClipboardHistory':
      s.clipboardHistory = [];
      return 'Ok';
    case 'SendControl': {
      const p = (r as { SendControl: { device: string; command: ControlCommandDto } }).SendControl;
      s.controlSeq += 1;
      const msg = applyControlMock(s, p.device, p.command);
      return { ControlResult: { req_id: s.controlSeq, ok: true, message: msg } };
    }
    case 'WakePeer': {
      const p = (r as { WakePeer: { device: string } }).WakePeer;
      s.logs = [
        ...s.logs,
        {
          seq: (s.logs[s.logs.length - 1]?.seq ?? 0) + 1,
          timestamp_ms: Date.now(),
          level: 'INFO',
          target: 'bridge_feature_fleet',
          message: `WoL magic packet broadcast for ${p.device.slice(0, 8)}`,
        },
      ];
      return 'Ok';
    }
    case 'DiagnoseNetwork':
      return { NetworkDiagnosis: s.diagnosis };
    case 'RepairWindowsNetwork':
      return { RepairResult: applyWindowsRepairMock(s) };
    case 'PendingPairingRequests':
      return { PendingPairingRequests: s.pendingPairings };
    case 'AcceptPairing': {
      const dev = (r as { AcceptPairing: { device: string } }).AcceptPairing.device;
      const req = s.pendingPairings.find((p) => matchesDevice(p.device, dev));
      s.pendingPairings = s.pendingPairings.filter((p) => !matchesDevice(p.device, dev));
      if (req && !s.devices.some((d) => sameId(d.id, req.device))) {
        s.devices = [
          ...s.devices,
          { id: req.device, name: req.name, connected: true, granted: [1, 2, 3, 5], last_seen: null, mac_addrs: [] },
        ];
      }
      return 'Ok';
    }
    case 'DeclinePairing': {
      const dev = (r as { DeclinePairing: { device: string } }).DeclinePairing.device;
      s.pendingPairings = s.pendingPairings.filter((p) => !matchesDevice(p.device, dev));
      return 'Ok';
    }
    case 'Logs': {
      const since = (r as { Logs: { since: number } }).Logs.since;
      const entries = s.logs.filter((l) => l.seq > since);
      const next = s.logs.length > 0 ? s.logs[s.logs.length - 1]!.seq : since;
      return { Logs: { next, entries } };
    }
    case 'Events': {
      const e = s.events;
      s.events = { Events: { next: 1, events: [] } };
      return e;
    }
    case 'OpenPairing':
      return { PairingInvite: { code: '483921', qr_uri: 'bridge://pair?c=483921', expires_secs: 120 } };
    case 'ClosePairing':
      return 'Ok';
    case 'Pair':
      return { Paired: { device: id(4) } };
    case 'Unpair': {
      const dev = (r as { Unpair: { device: string } }).Unpair.device;
      s.devices = s.devices.filter((d) => !matchesDevice(d.id, dev));
      return 'Ok';
    }
    case 'Pause':
    case 'Resume':
    case 'Leave':
    case 'Rejoin':
      s.status = { ...s.status, state: key(r) === 'Pause' ? 'Paused' : key(r) === 'Leave' ? 'Left' : 'Connected' };
      return 'Ok';
    case 'SetLayout': {
      const screens = (r as { SetLayout: { screens: ScreenPlacement[] } }).SetLayout.screens;
      const counter = (s.status.layout?.version.counter ?? 0) + 1;
      s.status = { ...s.status, layout: { version: { counter, device: ME }, screens } };
      return 'Ok';
    }
    case 'SetPermissions': {
      const p = (r as { SetPermissions: { device: string; granted: number[] } }).SetPermissions;
      s.devices = s.devices.map((d) => (matchesDevice(d.id, p.device) ? { ...d, granted: p.granted } : d));
      return 'Ok';
    }
    case 'SaveProfile': {
      const p = (r as { SaveProfile: { name: string; auto_join: boolean } }).SaveProfile;
      s.profiles = [...s.profiles.filter((x) => x.name !== p.name), { name: p.name, networks: 1, auto_join: p.auto_join, current: true }];
      return 'Ok';
    }
    case 'ForgetProfile': {
      const p = (r as { ForgetProfile: { name: string } }).ForgetProfile;
      s.profiles = s.profiles.filter((x) => x.name !== p.name);
      return 'Ok';
    }
    case 'Send': {
      const p = (r as { Send: { device: string; paths: string[] } }).Send;
      const targetDev = s.devices.find((d) => matchesDevice(d.id, p.device))?.id ?? LAPTOP;
      s.transfers = [
        ...s.transfers,
        {
          id: `t${s.transfers.length + 1}`,
          device: targetDev,
          outgoing: true,
          items: p.paths.length,
          bytes: 1 << 20,
          done_bytes: 1 << 19,
          state: 'running',
          names: p.paths.map((x) => x.split(/[\\/]/).pop() ?? x),
        },
      ];
      return { Transfer: { id: `t${s.transfers.length}` } };
    }
    case 'CancelTransfer': {
      const tid = (r as { CancelTransfer: { id: string } }).CancelTransfer.id;
      s.transfers = s.transfers.map((t) => (t.id === tid ? { ...t, state: 'cancelled' } : t));
      return 'Ok';
    }
    case 'AcceptTransfer': {
      const tid = (r as { AcceptTransfer: { id: string } }).AcceptTransfer.id;
      s.transfers = s.transfers.map((t) => (t.id === tid ? { ...t, state: 'running' } : t));
      return 'Ok';
    }
    case 'DeclineTransfer': {
      const tid = (r as { DeclineTransfer: { id: string } }).DeclineTransfer.id;
      s.transfers = s.transfers.map((t) => (t.id === tid ? { ...t, state: 'declined: NotAllowed' } : t));
      return 'Ok';
    }
    default:
      return 'Ok';
  }
}

declare global {
  interface Window {
    __bridgeRequests: Request[];
    __bridgeMock?: MockState;
  }
}

export function install() {
  const s = initialState();
  // Showcase a rich ready-to-install release banner in `build:mock` / Playwright preview mode.
  s.updateState = {
    kind: 'ready',
    version: '0.2.1',
    asset: 'Bridge_0.2.1_x64-setup.exe',
    file_path: 'C:\\Users\\me\\AppData\\Local\\bridge\\updates\\0.2.1\\Bridge_0.2.1_x64-setup.exe',
    sha256: 'a'.repeat(64),
    notes:
      '- Fleet Control: volume, media, Wake-on-LAN & remote URL launch\n- Network Doctor with one-click Windows profile & firewall repair\n- Sky, Honey & Ink redesign + dark Dusk Hive theme',
    html_url: 'https://github.com/LitrumCoder/Bridge/releases/tag/v0.2.1',
  };
  window.__bridgeRequests = [];
  window.__bridgeMock = s;
  mockWindows('main');
  mockIPC((cmd, args) => {
    if (cmd === 'ipc') {
      const request = (args as { request: Request }).request;
      window.__bridgeRequests.push(request);
      return handle(s, request);
    }
    if (cmd === 'qr_svg') {
      return '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 21 21"><rect width="21" height="21" fill="#FFFDF5"/><path fill="#16120F" d="M2 2h6v6H2zm1 1v4h4V3zm1 1h2v2H4zm9-2h6v6h-6zm1 1v4h4V3zm1 1h2v2h-2zM2 13h6v6H2zm1 1v4h4v-4zm1 1h2v2H4zm6-5h2v2h-2zm3 0h2v2h-2zm3 3h2v2h-2zm-5 2h3v3h-3zm5 2h2v2h-2z"/></svg>';
    }
    if (cmd === 'start_daemon') return null;
    if (cmd === 'get_ui_autostart') return s.uiAutostart;
    if (cmd === 'set_ui_autostart') {
      s.uiAutostart = (args as { enabled: boolean }).enabled;
      return null;
    }
    if (cmd === 'app_version') return '0.2.0';
    if (cmd === 'get_update_status') return s.updateState;
    if (cmd === 'check_for_updates') {
      s.updateState = { kind: 'upToDate', current: '0.2.0' };
      return s.updateState;
    }
    if (cmd === 'install_update') return null;
    if (cmd === 'get_auto_update') return s.autoUpdate;
    if (cmd === 'set_auto_update') {
      s.autoUpdate = (args as { enabled: boolean }).enabled;
      return null;
    }
    if (cmd === 'get_update_channel') return s.updateChannel;
    if (cmd === 'set_update_channel') {
      s.updateChannel = (args as { channel: UpdateChannel }).channel;
      return null;
    }
    if (cmd === 'get_skipped_version') return s.skippedVersion;
    if (cmd === 'skip_update_version') {
      s.skippedVersion = (args as { version: string | null }).version;
      if (s.skippedVersion && s.updateState.kind === 'ready' && s.updateState.version === s.skippedVersion) {
        s.updateState = { kind: 'upToDate', current: '0.2.0' };
      }
      return null;
    }
    if (cmd === 'diagnose_network') return s.diagnosis;
    if (cmd === 'repair_windows_network') return applyWindowsRepairMock(s);
    if (cmd === 'pending_pairing_requests') return s.pendingPairings;
    if (cmd === 'accept_pairing') {
      handle(s, { AcceptPairing: { device: (args as { device: string }).device } });
      return null;
    }
    if (cmd === 'decline_pairing') {
      handle(s, { DeclinePairing: { device: (args as { device: string }).device } });
      return null;
    }
    if (cmd === 'plugin:dialog|open') return ['C:\\Users\\me\\photo.jpg'];
    return null;
  });
}
