import { invoke } from '@tauri-apps/api/core';

import type {
  IncomingPairRequest,
  NetworkDiagnosis,
  RepairResult,
  Request,
  Response,
  UpdateChannel,
  UpdateState,
} from './types';

/** Sends one request to the daemon through the app's Rust side; errors become exceptions. */
export async function call(request: Request): Promise<Response> {
  const response = await invoke<Response>('ipc', { request });
  if (typeof response === 'object' && response !== null && 'Error' in response) {
    throw new Error(response.Error);
  }
  return response;
}

/** Narrows a response to one variant, or throws if the daemon answered something else. */
export function expect<K extends string>(response: Response, key: K): Extract<Response, Record<K, unknown>>[K] {
  if (typeof response === 'object' && response !== null && key in response) {
    return (response as unknown as Record<K, never>)[key];
  }
  throw new Error(`unexpected reply: ${JSON.stringify(response)}`);
}

export async function qrSvg(text: string): Promise<string> {
  return invoke<string>('qr_svg', { text });
}

export async function startDaemon(): Promise<void> {
  await invoke<void>('start_daemon');
}

export async function getUiAutostart(): Promise<boolean> {
  return invoke<boolean>('get_ui_autostart');
}

export async function setUiAutostart(enabled: boolean): Promise<void> {
  await invoke<void>('set_ui_autostart', { enabled });
}

export async function appVersion(): Promise<string> {
  return invoke<string>('app_version');
}

export async function getUpdateStatus(): Promise<UpdateState> {
  return invoke<UpdateState>('get_update_status');
}

export async function checkForUpdates(): Promise<UpdateState> {
  return invoke<UpdateState>('check_for_updates');
}

export async function installUpdate(silent?: boolean): Promise<void> {
  await invoke<void>('install_update', silent === undefined ? {} : { silent });
}

export async function getAutoUpdate(): Promise<boolean> {
  return invoke<boolean>('get_auto_update');
}

export async function setAutoUpdate(enabled: boolean): Promise<void> {
  await invoke<void>('set_auto_update', { enabled });
}

export async function getUpdateChannel(): Promise<UpdateChannel> {
  return invoke<UpdateChannel>('get_update_channel');
}

export async function setUpdateChannel(channel: UpdateChannel): Promise<void> {
  await invoke<void>('set_update_channel', { channel });
}

export async function getSkippedVersion(): Promise<string | null> {
  return invoke<string | null>('get_skipped_version');
}

export async function skipUpdateVersion(version: string | null): Promise<void> {
  await invoke<void>('skip_update_version', { version });
}

export async function diagnoseNetwork(): Promise<NetworkDiagnosis> {
  return invoke<NetworkDiagnosis>('diagnose_network');
}

export async function repairWindowsNetwork(): Promise<RepairResult> {
  return invoke<RepairResult>('repair_windows_network');
}

export async function pendingPairingRequests(): Promise<IncomingPairRequest[]> {
  return invoke<IncomingPairRequest[]>('pending_pairing_requests');
}

export async function acceptPairing(device: string): Promise<void> {
  await invoke<void>('accept_pairing', { device });
}

export async function declinePairing(device: string): Promise<void> {
  await invoke<void>('decline_pairing', { device });
}
