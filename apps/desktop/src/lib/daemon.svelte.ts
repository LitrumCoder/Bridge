import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import { base32, fingerprint, sameId } from './base32';
import {
  acceptPairing,
  call,
  declinePairing,
  diagnoseNetwork,
  expect,
  getUiAutostart,
  pendingPairingRequests,
  repairWindowsNetwork,
  startDaemon,
} from './ipc';
import type {
  ClipboardHistoryEntry,
  ControlCommandDto,
  ControlResultDto,
  DaemonSettings,
  DeviceEntry,
  DeviceId,
  IncomingPairRequest,
  LicenseStatusDto,
  LogEntry,
  MidiPortInfo,
  MidiStreamEntry,
  NearbyEntry,
  NetworkDiagnosis,
  NodeStatus,
  PlatformCaps,
  ProfileEntry,
  RepairResult,
  Request,
  TransferEntry,
  UiEvent,
} from './types';

export type Cursor = { kind: 'here' } | { kind: 'on'; device: DeviceId } | { kind: 'locked' };

export interface ControlNotice {
  device: string;
  ok: boolean;
  message: string;
}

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
  clipboardHistory = $state<ClipboardHistoryEntry[]>([]);
  pendingPairings = $state<IncomingPairRequest[]>([]);
  license = $state<LicenseStatusDto | null>(null);
  diagnosis = $state<NetworkDiagnosis | null>(null);
  diagnosing = $state(false);
  repairing = $state(false);
  lastRepair = $state<RepairResult | null>(null);
  cursor = $state<Cursor>({ kind: 'here' });
  shakeBanner = $state<string | null>(null);
  pingBanner = $state<string | null>(null);
  controlNotice = $state<ControlNotice | null>(null);
  dismissedNotes = $state(false);
  down = $state(false);
  error = $state<string | null>(null);
  pendingTransfers = $derived(this.transfers.filter((t) => t.state === 'pending'));

  private since = 0;
  private logSince = 0;
  private timer: ReturnType<typeof setInterval> | null = null;
  private shakeTimer: ReturnType<typeof setTimeout> | null = null;
  private pingTimer: ReturnType<typeof setTimeout> | null = null;
  private noticeTimer: ReturnType<typeof setTimeout> | null = null;
  private unlisten: UnlistenFn | null = null;

  async refresh() {
    try {
      const [
        status,
        devices,
        nearby,
        transfers,
        profiles,
        midi,
        events,
        logs,
        settings,
        caps,
        midiPorts,
        license,
        clipHistory,
        pairReqs,
      ] = await Promise.all([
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
        call('GetLicense').catch(() => null),
        call('ClipboardHistory').catch(() => ({ ClipboardHistory: [] })),
        pendingPairingRequests().catch(() =>
          call('PendingPairingRequests')
            .then((r) => expect(r, 'PendingPairingRequests'))
            .catch(() => []),
        ),
      ]);
      this.status = expect(status, 'Status');
      this.devices = expect(devices, 'Devices');
      this.nearby = expect(nearby, 'Nearby');
      this.transfers = expect(transfers, 'Transfers');
      this.profiles = expect(profiles, 'Profiles');
      this.midi = expect(midi, 'Midi');
      this.midiPorts = expect(midiPorts, 'MidiPorts');
      this.pendingPairings = Array.isArray(pairReqs) ? pairReqs : [];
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
      if (license && typeof license === 'object' && 'License' in license) {
        this.license = license.License;
      }
      if (clipHistory && typeof clipHistory === 'object' && 'ClipboardHistory' in clipHistory) {
        this.clipboardHistory = clipHistory.ClipboardHistory;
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
    } else if ('PeerPinged' in e) {
      const name = this.nameOf(e.PeerPinged.device) || fingerprint(e.PeerPinged.device);
      this.pingBanner = name;
      if (this.pingTimer) clearTimeout(this.pingTimer);
      this.pingTimer = setTimeout(() => {
        this.pingBanner = null;
      }, 3200);
    } else if ('TelemetryUpdated' in e && this.status) {
      const { device, telemetry } = e.TelemetryUpdated;
      this.status = {
        ...this.status,
        peers: this.status.peers.map((p) => (sameId(p.id, device) ? { ...p, telemetry } : p)),
      };
    } else if ('IncomingPairingRequest' in e) {
      const req = e.IncomingPairingRequest;
      const key = base32(req.device);
      const exists = this.pendingPairings.some((p) => base32(p.device) === key);
      this.pendingPairings = exists
        ? this.pendingPairings.map((p) => (base32(p.device) === key ? req : p))
        : [req, ...this.pendingPairings];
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

  private showControlNotice(notice: ControlNotice) {
    this.controlNotice = notice;
    if (this.noticeTimer) clearTimeout(this.noticeTimer);
    this.noticeTimer = setTimeout(() => {
      this.controlNotice = null;
    }, 3200);
  }

  async sendControl(device: string, command: ControlCommandDto): Promise<ControlResultDto | null> {
    try {
      const r = await call({ SendControl: { device, command } });
      this.error = null;
      const result = expect(r, 'ControlResult');
      this.showControlNotice({ device, ok: result.ok, message: result.message });
      await this.refresh();
      return result;
    } catch (e) {
      const message = String(e instanceof Error ? e.message : e);
      this.error = message;
      this.showControlNotice({ device, ok: false, message });
      return null;
    }
  }

  async wakePeer(device: string): Promise<boolean> {
    const r = await this.run({ WakePeer: { device } });
    if (r) {
      this.showControlNotice({ device, ok: true, message: 'WoL magic packet sent' });
      return true;
    }
    return false;
  }

  async replayClipboard(id: number): Promise<boolean> {
    return (await this.run({ ReplayClipboardHistory: { id } })) !== null;
  }

  async clearClipboardHistory(): Promise<boolean> {
    const ok = (await this.run('ClearClipboardHistory')) !== null;
    if (ok) this.clipboardHistory = [];
    return ok;
  }

  async runDiagnosis(): Promise<NetworkDiagnosis | null> {
    this.diagnosing = true;
    try {
      let diag: NetworkDiagnosis;
      try {
        diag = await diagnoseNetwork();
      } catch {
        diag = expect(await call('DiagnoseNetwork'), 'NetworkDiagnosis');
      }
      this.diagnosis = diag;
      this.error = null;
      return diag;
    } catch (e) {
      this.error = String(e instanceof Error ? e.message : e);
      return null;
    } finally {
      this.diagnosing = false;
    }
  }

  async runWindowsRepair(): Promise<RepairResult | null> {
    this.repairing = true;
    try {
      let res: RepairResult;
      try {
        res = await repairWindowsNetwork();
      } catch {
        res = expect(await call('RepairWindowsNetwork'), 'RepairResult');
      }
      this.lastRepair = res;
      if (res.diagnosis_after) {
        this.diagnosis = res.diagnosis_after;
      }
      this.error = null;
      await this.refresh();
      return res;
    } catch (e) {
      this.error = String(e instanceof Error ? e.message : e);
      return null;
    } finally {
      this.repairing = false;
    }
  }

  async approvePairing(device: string): Promise<boolean> {
    try {
      try {
        await acceptPairing(device);
      } catch {
        await call({ AcceptPairing: { device } });
      }
      this.pendingPairings = this.pendingPairings.filter((p) => base32(p.device) !== device && p.fingerprint !== device);
      this.error = null;
      await this.refresh();
      return true;
    } catch (e) {
      this.error = String(e instanceof Error ? e.message : e);
      return false;
    }
  }

  async rejectPairing(device: string): Promise<boolean> {
    try {
      try {
        await declinePairing(device);
      } catch {
        await call({ DeclinePairing: { device } });
      }
      this.pendingPairings = this.pendingPairings.filter((p) => base32(p.device) !== device && p.fingerprint !== device);
      this.error = null;
      await this.refresh();
      return true;
    } catch (e) {
      this.error = String(e instanceof Error ? e.message : e);
      return false;
    }
  }

  async activateLicense(key: string): Promise<LicenseStatusDto | null> {
    try {
      const r = await call({ ActivateLicense: { key: key.trim() } });
      const status = expect(r, 'License');
      this.license = status;
      this.error = null;
      return status;
    } catch (e) {
      this.error = String(e instanceof Error ? e.message : e);
      return null;
    }
  }

  async clearLicense(): Promise<LicenseStatusDto | null> {
    try {
      const r = await call('ClearLicense');
      const status = expect(r, 'License');
      this.license = status;
      this.error = null;
      return status;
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
    if (this.pingTimer) clearTimeout(this.pingTimer);
    this.pingTimer = null;
    if (this.noticeTimer) clearTimeout(this.noticeTimer);
    this.noticeTimer = null;
    if (this.unlisten) {
      this.unlisten();
      this.unlisten = null;
    }
  }

  /** Clears cached state and cursors (used when re-initializing in tests). */
  reset() {
    this.stop();
    this.since = 0;
    this.logSince = 0;
    this.status = null;
    this.devices = [];
    this.nearby = [];
    this.transfers = [];
    this.profiles = [];
    this.midi = [];
    this.midiPorts = [];
    this.logs = [];
    this.daemonSettings = null;
    this.caps = null;
    this.clipboardHistory = [];
    this.pendingPairings = [];
    this.license = null;
    this.diagnosis = null;
    this.lastRepair = null;
    this.cursor = { kind: 'here' };
    this.shakeBanner = null;
    this.pingBanner = null;
    this.controlNotice = null;
    this.dismissedNotes = false;
    this.down = false;
    this.error = null;
  }
}

export const daemon = new Daemon();
