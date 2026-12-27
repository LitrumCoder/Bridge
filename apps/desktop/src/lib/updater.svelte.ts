import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import {
  appVersion,
  checkForUpdates,
  getAutoUpdate,
  getSkippedVersion,
  getUpdateChannel,
  getUpdateStatus,
  installUpdate,
  setAutoUpdate as setAutoUpdateCmd,
  setUpdateChannel as setUpdateChannelCmd,
  skipUpdateVersion,
} from './ipc';
import type { PeerStatus, UpdateChannel, UpdateState } from './types';
import { isPeerOutdated } from './version';

class UpdaterStore {
  status = $state<UpdateState>({ kind: 'idle' });
  autoUpdate = $state(true);
  channel = $state<UpdateChannel>('stable');
  skippedVersion = $state<string | null>(null);
  silentInstall = $state(false);
  version = $state('0.2.0');
  dismissedVersion = $state<string | null>(null);
  private unlisten: UnlistenFn | null = null;

  async start() {
    this.stop();
    try {
      this.version = await appVersion();
    } catch {
      // Keep default version in non-Tauri/test contexts.
    }
    try {
      this.autoUpdate = await getAutoUpdate();
    } catch {
      // Default remains true.
    }
    try {
      this.channel = await getUpdateChannel();
    } catch {
      this.channel = 'stable';
    }
    try {
      this.skippedVersion = await getSkippedVersion();
    } catch {
      this.skippedVersion = null;
    }
    try {
      this.status = await getUpdateStatus();
    } catch {
      this.status = { kind: 'idle' };
    }
    try {
      this.unlisten = await listen<UpdateState>('update-status', (ev) => {
        this.status = ev.payload;
      });
    } catch {
      // Event API is unavailable in mock/Vitest environments.
    }
  }

  stop() {
    if (this.unlisten) {
      this.unlisten();
      this.unlisten = null;
    }
  }

  async checkNow() {
    this.dismissedVersion = null;
    this.status = { kind: 'checking' };
    try {
      this.status = await checkForUpdates();
    } catch (e) {
      this.status = { kind: 'error', message: e instanceof Error ? e.message : String(e) };
    }
  }

  async install(silent?: boolean) {
    try {
      const useSilent = silent ?? this.silentInstall;
      await installUpdate(useSilent);
    } catch (e) {
      this.status = { kind: 'error', message: e instanceof Error ? e.message : String(e) };
    }
  }

  async setAutoUpdate(enabled: boolean) {
    this.autoUpdate = enabled;
    try {
      await setAutoUpdateCmd(enabled);
    } catch {
      // Best effort.
    }
  }

  async setChannel(channel: UpdateChannel) {
    this.channel = channel;
    try {
      await setUpdateChannelCmd(channel);
    } catch {
      // Best effort.
    }
  }

  async skipVersion(version: string | null) {
    this.skippedVersion = version;
    try {
      await skipUpdateVersion(version);
      if (version && this.status.kind === 'ready' && this.status.version === version) {
        this.status = { kind: 'upToDate', current: this.version };
      }
    } catch (e) {
      this.status = { kind: 'error', message: e instanceof Error ? e.message : String(e) };
    }
  }

  dismiss() {
    if (this.status.kind === 'ready') {
      this.dismissedVersion = this.status.version;
    }
  }

  outdatedPeers(peers: PeerStatus[]): PeerStatus[] {
    return peers.filter((p) => isPeerOutdated(p, this.version));
  }
}

export const updater = new UpdaterStore();
