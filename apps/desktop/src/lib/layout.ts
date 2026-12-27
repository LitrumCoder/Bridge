import { sameId } from './base32';
import type { DeviceId, RectMm, ScreenPlacement } from './types';

/** Edges closer than this (mm) snap together, like `SNAP_MM` in the core (2 mm) but generous for a mouse. */
export const SNAP_MM = 12;

export function bounds(rects: RectMm[]): RectMm {
  if (rects.length === 0) return { x: 0, y: 0, w: 1, h: 1 };
  const x = Math.min(...rects.map((r) => r.x));
  const y = Math.min(...rects.map((r) => r.y));
  const r = Math.max(...rects.map((r) => r.x + r.w));
  const b = Math.max(...rects.map((r) => r.y + r.h));
  return { x, y, w: r - x, h: b - y };
}

export function devices(screens: ScreenPlacement[]): DeviceId[] {
  const out: DeviceId[] = [];
  for (const s of screens) {
    if (!out.some((d) => sameId(d, s.device))) out.push(s.device);
  }
  return out;
}

export function deviceBounds(screens: ScreenPlacement[], device: DeviceId): RectMm {
  return bounds(screens.filter((s) => sameId(s.device, device)).map((s) => s.rect_mm));
}

/** Moves every screen of `device` by (dx, dy) millimetres. */
export function moveDevice(screens: ScreenPlacement[], device: DeviceId, dx: number, dy: number): ScreenPlacement[] {
  return screens.map((s) =>
    sameId(s.device, device) ? { ...s, rect_mm: { ...s.rect_mm, x: s.rect_mm.x + dx, y: s.rect_mm.y + dy } } : s,
  );
}

function nearestMulti(ownSpans: [number, number][], otherSpans: [number, number][], limit: number): number {
  let best = 0;
  let bestDist = limit + 1;
  for (const own of ownSpans) {
    for (const [a, b] of otherSpans) {
      for (const delta of [a - own[1], b - own[0], a - own[0], b - own[1]]) {
        if (Math.abs(delta) < bestDist) {
          best = delta;
          bestDist = Math.abs(delta);
        }
      }
    }
  }
  return bestDist <= limit ? best : 0;
}

/** Shifts `device` so any of its monitor edges meet the nearest monitor edges of other devices within `limit` mm. */
export function snap(screens: ScreenPlacement[], device: DeviceId, limit = SNAP_MM): ScreenPlacement[] {
  const ownRects = screens.filter((s) => sameId(s.device, device)).map((s) => s.rect_mm);
  const otherRects = screens.filter((s) => !sameId(s.device, device)).map((s) => s.rect_mm);
  if (ownRects.length === 0 || otherRects.length === 0) return screens;
  const dx = nearestMulti(
    ownRects.map((r) => [r.x, r.x + r.w]),
    otherRects.map((o) => [o.x, o.x + o.w]),
    limit,
  );
  const dy = nearestMulti(
    ownRects.map((r) => [r.y, r.y + r.h]),
    otherRects.map((o) => [o.y, o.y + o.h]),
    limit,
  );
  return dx === 0 && dy === 0 ? screens : moveDevice(screens, device, dx, dy);
}

/** Picks the best monitor to display a device's name label (leftmost, breaking ties by topmost). */
export function labelScreen(screens: ScreenPlacement[], device: DeviceId): ScreenPlacement | undefined {
  const mine = screens.filter((s) => sameId(s.device, device));
  if (mine.length === 0) return undefined;
  return mine.reduce((best, cur) =>
    cur.rect_mm.x < best.rect_mm.x - 1 ||
    (Math.abs(cur.rect_mm.x - best.rect_mm.x) <= 1 && cur.rect_mm.y < best.rect_mm.y)
      ? cur
      : best,
  );
}
