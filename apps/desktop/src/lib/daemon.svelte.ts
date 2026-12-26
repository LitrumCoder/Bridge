import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import { sameId } from './base32';
import { call, expect, getUiAutostart, startDaemon } from './ipc';
import type {
  DaemonSettings,
  DeviceEntry,
  DeviceId,
  LogEntry,
  MidiPortInfo,
  MidiStreamEntry,
  NearbyEntry,
  NodeStatus,
  PlatformCaps,
  ProfileEntry,
  Request,
  TransferEntry,
  UiEvent,
} from './types';

export type Cursor = { kind: 'here' } | { kind: 'on'; device: DeviceId } | { kind: 'locked' };

/** What the UI shows, refreshed from the daemon and updated live via IPC events. */
class Daemon {
  status = $state<NodeStatus | null>(null);
  devices = $state<DeviceEntry[]>([]);
  nearby = $state<NearbyEntry[]>([]);
  transfers = $state<TransferEntry[]>([]);
  profiles = $state<ProfileEntry[]>([]);
  midi = $state<MidiStreamEntry[]>([]);
  midiPorts = $state<MidiPortInfo[]>([]);
  logs = $state<LogEntry[]>([]);
  daemonSettings = $state<DaemonSettings | null>(null);
  uiAutostart = $state(false);
  caps = $state<PlatformCaps | null>(null);
  cursor = $state<Cursor>({ kind: 'here' });
  shakeBanner = $state<string | null>(null);
  dismissedNotes = $state(false);
  down = $state(false);
  error = $state<string | null>(null);
  pendingTransfers = $derived(this.transfers.filter((t) => t.state === 'pending'));

  private since = 0;
  private logSince = 0;
  private timer: ReturnType<typeof setInterval> | null = null;
  private shakeTimer: ReturnType<typeof setTimeout> | null = null;
  private unlisten: UnlistenFn | null = null;

  async refresh() {
    try {
      const [status, devices, nearby, transfers, profiles, midi, events, logs, settings, caps, midiPorts] =
        await Promise.all([
          call('Status'),
          call('Devices'),
          call('Nearby'),
          call('Transfers').catch(() => ({ Transfers: [] })),
          call('Profiles'),
          call('MidiStreams'),
          call({ Events: { since: this.since } }),
          call({ Logs: { since: this.logSince } }).catch(() => ({ Logs: { next: this.logSince, entries: [] } })),
          call('GetSettings').catch(() => null),
          call('Capabilities').catch(() => null),
          call('MidiPorts').catch(() => ({ MidiPorts: [] })),
        ]);
      this.status = expect(status, 'Status');
      this.devices = expect(devices, 'Devices');
      this.nearby = expect(nearby, 'Nearby');
      this.transfers = expect(transfers, 'Transfers');
      this.profiles = expect(profiles, 'Profiles');
      this.midi = expect(midi, 'Midi');
      this.midiPorts = expect(midiPorts, 'MidiPorts');
      const ev = expect(events, 'Events');
      this.since = ev.next;
      for (const e of ev.events) this.apply(e);
      const l = expect(logs, 'Logs');
      if (l.entries.length > 0) {
        this.logs = [...this.logs, ...l.entries].slice(-500);
      }
      this.logSince = l.next;
      if (settings && typeof settings === 'object' && 'Settings' in settings) {
        this.daemonSettings = settings.Settings;
      }
      if (caps && typeof caps === 'object' && 'Capabilities' in caps) {
        this.caps = caps.Capabilities;
      }
      this.down = false;
    } catch (e) {
      this.down = true;
      this.error = String(e);
    }
  }

  apply(e: UiEvent) {
    if (e === 'Returned') {
      this.cursor = { kind: 'here' };
    } else if ('Entered' in e) {
      this.cursor = { kind: 'on', device: e.Entered.device };
    } else if ('Locked' in e) {
      if (e.Locked) this.cursor = { kind: 'locked' };
      else if (this.cursor.kind === 'locked') this.cursor = { kind: 'here' };
    } else if ('Shake' in e) {
      const name = this.nameOf(e.Shake.device) || 'device';
      this.shakeBanner = name;
      if (this.shakeTimer) clearTimeout(this.shakeTimer);
      this.shakeTimer = setTimeout(() => {
        this.shakeBanner = null;
      }, 2200);
    } else if ('IncomingTransfer' in e) {
      void this.refresh();
    } else if ('TransferUpdated' in e) {
      const updated = e.TransferUpdated;
      const idx = this.transfers.findIndex((t) => t.id === updated.id);
      if (idx >= 0) {
        this.transfers = this.transfers.map((t, i) => (i === idx ? updated : t));
      } else {
        this.transfers = [...this.transfers, updated];
      }
    } else if ('Log' in e) {
      if (!this.logs.some((x) => x.seq === e.Log.seq)) {
        this.logs = [...this.logs, e.Log].slice(-500);
        this.logSince = Math.max(this.logSince, e.Log.seq);
      }
    } else if ('StateChanged' in e && this.status) {
      this.status = { ...this.status, state: e.StateChanged };
    }
  }

  /** Runs a command, reports a daemon error, and refreshes at once. */
  async run(request: Request) {
    try {
      const r = await call(request);
      this.error = null;
      await this.refresh();
      return r;
    } catch (e) {
      this.error = String(e instanceof Error ? e.message : e);
      return null;
    }
  }

  async startService() {
    try {
      await startDaemon();
      this.error = null;
      await this.refresh();
    } catch (e) {
      this.error = String(e instanceof Error ? e.message : e);
    }
  }

  nameOf(id: DeviceId): string {
    return (
      this.status?.peers.find((p) => sameId(p.id, id))?.name ??
      this.devices.find((d) => sameId(d.id, id))?.name ??
      (this.status && sameId(this.status.device_id, id) ? this.status.name : '')
    );
  }

  start() {
    void this.refresh();
    void getUiAutostart()
      .then((v) => {
        this.uiAutostart = v;
      })
      .catch(() => {});
    this.timer ??= setInterval(() => void this.refresh(), 1000);
    void listen<UiEvent>('bridge-event', (event) => {
      this.apply(event.payload);
    })
      .then((unlisten) => {
        this.unlisten = unlisten;
      })
      .catch(() => {
        // Running in Vite mock / Vitest jsdom without Tauri event bridge.
      });
  }

  stop() {
    if (this.timer) clearInterval(this.timer);
    this.timer = null;
    if (this.shakeTimer) clearTimeout(this.shakeTimer);
    this.shakeTimer = null;
    if (this.unlisten) {
      this.unlisten();
      this.unlisten = null;
    }
  }
}

export const daemon = new Daemon();
