import { PLATFORMS, type PeerStatus } from './types';

interface ParsedVersion {
  major: number;
  minor: number;
  patch: number;
  pre: string;
}

export function parseSemver(raw: string): ParsedVersion | null {
  const cleaned = raw.trim().replace(/^v/i, '');
  const match = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?/.exec(cleaned);
  if (!match) return null;
  return {
    major: Number(match[1]),
    minor: Number(match[2]),
    patch: Number(match[3]),
    pre: match[4] ?? '',
  };
}

/** Returns negative if a < b, 0 if equal, positive if a > b. */
export function compareVersions(a: string, b: string): number {
  const pa = parseSemver(a);
  const pb = parseSemver(b);
  if (!pa || !pb) return a.localeCompare(b);
  if (pa.major !== pb.major) return pa.major - pb.major;
  if (pa.minor !== pb.minor) return pa.minor - pb.minor;
  if (pa.patch !== pb.patch) return pa.patch - pb.patch;
  if (pa.pre === pb.pre) return 0;
  if (!pa.pre) return 1;
  if (!pb.pre) return -1;
  return pa.pre.localeCompare(pb.pre);
}

/** True when a peer reports a strictly older app version than `currentVersion`. */
export function isPeerOutdated(peer: PeerStatus, currentVersion: string): boolean {
  const peerVer = peer.telemetry?.app_version || peer.app_version;
  if (!peerVer || !parseSemver(peerVer) || !parseSemver(currentVersion)) return false;
  return compareVersions(peerVer, currentVersion) < 0;
}

export function formatBytes(n: number): string {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let val = Math.max(0, n);
  let i = 0;
  while (val >= 1024 && i < units.length - 1) {
    val /= 1024;
    i++;
  }
  return `${val.toFixed(i ? 1 : 0)} ${units[i]}`;
}

export function formatSpeed(bytesPerSec: number | null | undefined): string {
  if (!bytesPerSec || bytesPerSec <= 0) return '';
  return `${formatBytes(bytesPerSec)}/s`;
}

export function formatEta(secs: number | null | undefined, lang: 'ru' | 'en' = 'ru'): string {
  if (secs == null || !Number.isFinite(secs) || secs < 0) return '';
  const s = Math.round(secs);
  if (s < 60) return lang === 'ru' ? `${s} с` : `${s}s`;
  const m = Math.floor(s / 60);
  const rem = s % 60;
  return lang === 'ru' ? `${m} м ${rem} с` : `${m}m ${rem}s`;
}

export function platformIcon(platform: number | string): 'windows' | 'macos' | 'linux' | 'android' | 'device' {
  if (typeof platform === 'string') {
    const p = platform.toLowerCase();
    if (p.includes('win')) return 'windows';
    if (p.includes('mac') || p.includes('darwin')) return 'macos';
    if (p.includes('linux')) return 'linux';
    if (p.includes('android')) return 'android';
    return 'device';
  }
  switch (platform) {
    case PLATFORMS.windows:
      return 'windows';
    case PLATFORMS.macos:
      return 'macos';
    case PLATFORMS.linux:
      return 'linux';
    case PLATFORMS.android:
      return 'android';
    default:
      return 'device';
  }
}

export function platformLabel(platform: number | string): string {
  const key = platformIcon(platform);
  switch (key) {
    case 'windows':
      return 'Windows';
    case 'macos':
      return 'macOS';
    case 'linux':
      return 'Linux';
    case 'android':
      return 'Android';
    default:
      return 'Device';
  }
}

export function isValidHttpUrl(raw: string): boolean {
  const trimmed = raw.trim();
  if (!trimmed) return false;
  try {
    const u = new URL(trimmed);
    return (u.protocol === 'http:' || u.protocol === 'https:') && u.hostname.length > 0;
  } catch {
    return false;
  }
}
