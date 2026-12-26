import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';

import type {
  DaemonSettings,
  DeviceEntry,
  LogEntry,
  MidiPortInfo,
  NodeStatus,
  PlatformCaps,
  Request,
  Response,
  ScreenPlacement,
  TransferEntry,
  UpdateState,
} from './types';

// A fake daemon for `npm run build:mock`, Vitest, and Playwright tests.

const id = (n: number) => Array.from({ length: 32 }, (_, i) => (i === 0 ? n : i));
export const ME = id(1);
export const LAPTOP = id(2);
export const PHONE = id(3);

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
  updateState: UpdateState;
  midiPorts: MidiPortInfo[];
  caps: PlatformCaps;
}

export function initialState(): MockState {
  return {
    status: {
      device_id: ME,
      name: 'desk',
      listen: '0.0.0.0:47800',
      state: 'Connected',
      peers: [{ id: LAPTOP, name: 'laptop', platform: 1, app_version: '0.9.0', rtt_us: 900, clock_offset_us: 10, state: 'Connected' }],
      layout: {
        version: { counter: 3, device: ME },
        screens: [screen(ME, 0, 600, 340), screen(LAPTOP, 600, 300, 190)],
      },
      network_profile: null,
    },
    devices: [
      { id: LAPTOP, name: 'laptop', connected: true, granted: [1, 2, 3], last_seen: null },
      { id: PHONE, name: 'phone', connected: false, granted: [2], last_seen: 1_700_000_000 },
    ],
    transfers: [],
    profiles: [],
    events: { Events: { next: 1, events: [{ Entered: { device: LAPTOP } }] } },
    logs: [
      { seq: 1, timestamp_ms: 1_700_000_000_000, level: 'INFO', target: 'bridged', message: 'bridged started' },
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
    },
    uiAutostart: false,
    autoUpdate: true,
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
  };
}

function key(r: Request): string {
  return typeof r === 'string' ? r : (Object.keys(r)[0] ?? '');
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
      s.devices = s.devices.map((d, i) => (i === 0 ? { ...d, granted: p.granted } : d));
      return 'Ok';
    }
    case 'SaveProfile': {
      const p = (r as { SaveProfile: { name: string; auto_join: boolean } }).SaveProfile;
      s.profiles = [...s.profiles, { name: p.name, networks: 1, auto_join: p.auto_join, current: true }];
      return 'Ok';
    }
    case 'ForgetProfile': {
      const p = (r as { ForgetProfile: { name: string } }).ForgetProfile;
      s.profiles = s.profiles.filter((x) => x.name !== p.name);
      return 'Ok';
    }
    case 'Send': {
      const p = (r as { Send: { device: string; paths: string[] } }).Send;
      s.transfers = [
        ...s.transfers,
        {
          id: `t${s.transfers.length + 1}`,
          device: LAPTOP,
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
  window.__bridgeRequests = [];
  window.__bridgeMock = s;
  mockWindows('main');
  mockIPC((cmd, args) => {
    if (cmd === 'ipc') {
      const request = (args as { request: Request }).request;
      window.__bridgeRequests.push(request);
      return handle(s, request);
    }
    if (cmd === 'qr_svg') return '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10"/></svg>';
    if (cmd === 'start_daemon') return null;
    if (cmd === 'get_ui_autostart') return s.uiAutostart;
    if (cmd === 'set_ui_autostart') {
      s.uiAutostart = (args as { enabled: boolean }).enabled;
      return null;
    }
    if (cmd === 'app_version') return '0.1.0';
    if (cmd === 'get_update_status') return s.updateState;
    if (cmd === 'check_for_updates') {
      s.updateState = { kind: 'upToDate', current: '0.1.0' };
      return s.updateState;
    }
    if (cmd === 'install_update') return null;
    if (cmd === 'get_auto_update') return s.autoUpdate;
    if (cmd === 'set_auto_update') {
      s.autoUpdate = (args as { enabled: boolean }).enabled;
      return null;
    }
    if (cmd === 'plugin:dialog|open') return ['C:\\Users\\me\\photo.jpg'];
    return null;
  });
}
