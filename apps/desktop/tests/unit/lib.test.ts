import { describe, expect, it } from 'vitest';

import { base32, fingerprint, sameId } from '../../src/lib/base32';
import { en } from '../../src/lib/i18n/en';
import { ru } from '../../src/lib/i18n/ru';
import { bounds, deviceBounds, devices, labelScreen, moveDevice, snap } from '../../src/lib/layout';
import { PLATFORMS, type PeerStatus, type ScreenPlacement } from '../../src/lib/types';
import {
  compareVersions,
  formatBytes,
  formatEta,
  formatSpeed,
  isPeerOutdated,
  isValidHttpUrl,
  platformIcon,
  platformLabel,
} from '../../src/lib/version';

const bytes = (s: string) => [...s].map((c) => c.charCodeAt(0));

describe('base32', () => {
  it('matches RFC 4648 vectors in lowercase without padding', () => {
    expect(base32([])).toBe('');
    expect(base32(bytes('f'))).toBe('my');
    expect(base32(bytes('fo'))).toBe('mzxq');
    expect(base32(bytes('foo'))).toBe('mzxw6');
    expect(base32(bytes('foob'))).toBe('mzxw6yq');
    expect(base32(bytes('fooba'))).toBe('mzxw6ytb');
    expect(base32(bytes('foobar'))).toBe('mzxw6ytboi');
  });

  it('gives 52 characters for a device id and an 8-character fingerprint', () => {
    const id = Array.from({ length: 32 }, (_, i) => i * 7);
    expect(base32(id)).toHaveLength(52);
    expect(fingerprint(id)).toBe(base32(id).slice(0, 8));
    expect(sameId(id, [...id])).toBe(true);
    expect(sameId(id, id.slice(1))).toBe(false);
  });
});

function keys(o: object, prefix = ''): string[] {
  return Object.entries(o).flatMap(([k, v]) =>
    typeof v === 'object' && v !== null ? keys(v, `${prefix}${k}.`) : [`${prefix}${k}`],
  );
}

describe('i18n', () => {
  it('has the same keys in both languages and no empty strings', () => {
    expect(keys(en).sort()).toEqual(keys(ru).sort());
    for (const dict of [en, ru]) {
      for (const k of keys(dict)) {
        const v = k.split('.').reduce<unknown>((o, p) => (o as Record<string, unknown>)[p], dict);
        expect(v, k).not.toBe('');
      }
    }
  });

  it('includes all 11 glossary hints in both languages', () => {
    const requiredHints = [
      'fingerprint',
      'rtt',
      'networkProfile',
      'uipi',
      'loopMidi',
      'accessibility',
      'waylandPortal',
      'wol',
      'permissions',
      'autoUpdate',
      'hotkeys',
    ];
    expect(Object.keys(ru.hints).sort()).toEqual([...requiredHints].sort());
    expect(Object.keys(en.hints).sort()).toEqual([...requiredHints].sort());
  });
});

const A = [1, 0];
const B = [2, 0];
function scr(device: number[], screen: number, x: number, y: number, w: number, h: number): ScreenPlacement {
  return { device, screen, px_width: 1920, px_height: 1080, origin_x: 0, origin_y: 0, scale_permille: 1000, rect_mm: { x, y, w, h } };
}

describe('layout', () => {
  const layout = [scr(A, 0, 0, 0, 500, 300), scr(A, 1, 500, 0, 500, 300), scr(B, 0, 1100, 50, 300, 200)];

  it('groups screens by device and computes bounds', () => {
    expect(devices(layout)).toEqual([A, B]);
    expect(deviceBounds(layout, A)).toEqual({ x: 0, y: 0, w: 1000, h: 300 });
    expect(bounds([])).toEqual({ x: 0, y: 0, w: 1, h: 1 });
  });

  it('moves all screens of one device together', () => {
    const moved = moveDevice(layout, A, 10, -5);
    expect(moved[0]?.rect_mm).toMatchObject({ x: 10, y: -5 });
    expect(moved[1]?.rect_mm).toMatchObject({ x: 510, y: -5 });
    expect(moved[2]).toBe(layout[2]);
  });

  it('snaps a device edge to a neighbour within the limit', () => {
    const near = moveDevice(layout, B, -92, -45);
    const snapped = snap(near, B);
    expect(deviceBounds(snapped, B)).toMatchObject({ x: 1000, y: 0 });
  });

  it('leaves a device alone when nothing is near', () => {
    expect(snap(layout, B)).toBe(layout);
  });

  it('snaps to individual screens of a mixed horizontal + vertical multi-monitor device and anchors label on leftmost monitor', () => {
    // Device A: horizontal monitor (y=100..400) + taller vertical monitor on the right (y=0..530).
    const mixed = [
      scr(A, 0, 0, 100, 597, 300),
      scr(A, 1, 597, 0, 298, 530),
      scr(B, 0, -354, 106, 350, 200),
    ];
    // Label must anchor on the leftmost monitor (y=100), not float in empty sky at y=0.
    expect(labelScreen(mixed, A)?.screen).toBe(0);
    // Device B sits 4 mm left of A[0] and 6 mm below A[0]'s top -> snaps cleanly to x=-350, y=100.
    const snapped = snap(mixed, B);
    expect(deviceBounds(snapped, B)).toMatchObject({ x: -350, y: 100 });
  });
});

describe('version & formatting helpers', () => {
  it('compares semver strings including prereleases and detects outdated peers', () => {
    expect(compareVersions('0.1.0', '0.2.0')).toBeLessThan(0);
    expect(compareVersions('v0.2.0-beta.1', '0.2.0')).toBeLessThan(0);
    expect(compareVersions('0.2.0', '0.2.0')).toBe(0);
    expect(compareVersions('0.2.1', '0.2.0')).toBeGreaterThan(0);

    const oldPeer: PeerStatus = {
      id: A,
      name: 'old',
      platform: PLATFORMS.macos,
      app_version: '0.1.0',
      rtt_us: 1200,
      clock_offset_us: 0,
      state: 'Connected',
    };
    const newPeer: PeerStatus = { ...oldPeer, app_version: '0.2.0' };
    expect(isPeerOutdated(oldPeer, '0.2.0')).toBe(true);
    expect(isPeerOutdated(newPeer, '0.2.0')).toBe(false);
  });

  it('formats sizes, speeds, ETAs, platforms, and validates http(s) URLs', () => {
    expect(formatBytes(512)).toBe('512 B');
    expect(formatBytes(1536)).toBe('1.5 KB');
    expect(formatSpeed(2 * 1024 * 1024)).toBe('2.0 MB/s');
    expect(formatEta(45, 'en')).toBe('45s');
    expect(formatEta(95, 'ru')).toBe('1 м 35 с');
    expect(platformIcon(PLATFORMS.windows)).toBe('windows');
    expect(platformIcon('android')).toBe('android');
    expect(platformLabel(PLATFORMS.linux)).toBe('Linux');
    expect(isValidHttpUrl('https://bridge.app/docs')).toBe(true);
    expect(isValidHttpUrl('http://192.168.1.10:8080')).toBe(true);
    expect(isValidHttpUrl('javascript:alert(1)')).toBe(false);
    expect(isValidHttpUrl('ftp://files.local')).toBe(false);
  });
});
