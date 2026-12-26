import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import {
  appVersion,
  checkForUpdates,
  getAutoUpdate,
  getUpdateStatus,
  installUpdate,
  setAutoUpdate as setAutoUpdateCmd,
} from './ipc';
import type { UpdateState } from './types';

class UpdaterStore {
  status = $state<UpdateState>({ kind: 'idle' });
  autoUpdate = $state(true);
  version = $state('0.1.0');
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

  async install() {
    try {
      await installUpdate();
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

  dismiss() {
    if (this.status.kind === 'ready') {
      this.dismissedVersion = this.status.version;
    }
  }
}

export const updater = new UpdaterStore();
