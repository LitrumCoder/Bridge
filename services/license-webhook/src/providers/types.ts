/**
 * Common types and plan-inference helpers shared across payment webhook providers.
 */

import type { LicensePlan } from "../license.ts";
import { defaultMaxDevices } from "../license.ts";

export type ProviderName = "lemon-squeezy" | "gumroad" | "paddle" | "yookassa" | "boosty";

export interface VerifiedOrder {
  provider: ProviderName;
  orderId: string;
  holder: string;
  email: string | null;
  plan: LicensePlan;
  /** Duration in days, or `null` for a lifetime license. */
  days: number | null;
  maxDevices: number;
  eventType: string;
}

export type ProviderOutcome =
  | { kind: "issue"; order: VerifiedOrder }
  | { kind: "ignore"; reason: string }
  | { kind: "reject"; status: number; reason: string };

export interface WebhookProviderSecrets {
  lemonSqueezySecret?: string;
  gumroadToken?: string;
  gumroadSellerId?: string;
  gumroadProductIds?: string[];
  paddleSecret?: string;
  paddleMaxAgeSecs?: number;
  yookassaSecret?: string;
  yookassaBasicAuth?: string;
  boostySecret?: string;
}

export function inferPlan(explicit?: string | null, label?: string | null): LicensePlan {
  const e = explicit?.trim().toLowerCase();
  if (e === "team") return "team";
  if (e === "pro") return "pro";
  const l = label?.toLowerCase() ?? "";
  if (l.includes("team") || l.includes("enterprise") || l.includes("studio")) {
    return "team";
  }
  return "pro";
}

export const MAX_DURATION_DAYS = 36_500;
export const MAX_ORDER_ID_LEN = 160;
const CONTROL_CHAR_RE = /[\u0000-\u001f\u007f-\u009f]/g;
const utf8Encoder = new TextEncoder();

export function inferDurationDays(
  explicitDays?: number | string | null,
  intervalHint?: string | null,
): number | null {
  if (explicitDays !== undefined && explicitDays !== null && explicitDays !== "") {
    const num = Number(explicitDays);
    if (Number.isFinite(num) && num > 0) {
      return Math.min(Math.floor(num), MAX_DURATION_DAYS);
    }
    if (num === 0) {
      return null;
    }
  }
  const hint = intervalHint?.trim().toLowerCase() ?? "";
  if (hint.includes("lifetime") || hint.includes("one_time") || hint.includes("once")) {
    return null;
  }
  if (hint.includes("year") || hint.includes("annual")) {
    return 365;
  }
  if (hint.includes("month")) {
    return 30;
  }
  return null;
}

export function resolveMaxDevices(
  plan: LicensePlan,
  explicit?: number | string | null,
): number {
  if (explicit !== undefined && explicit !== null && explicit !== "") {
    const parsed = Number(explicit);
    if (Number.isInteger(parsed) && parsed >= 0 && parsed <= 0xffff_ffff) {
      if (plan === "pro" && (parsed === 0 || parsed >= 3)) return parsed;
      if (plan === "team" && (parsed === 0 || parsed >= 10)) return parsed;
    }
  }
  return defaultMaxDevices(plan);
}

function truncateUtf8(input: string, maxBytes: number): string {
  if (utf8Encoder.encode(input).byteLength <= maxBytes) {
    return input;
  }
  let out = "";
  let used = 0;
  for (const ch of input) {
    const bytes = utf8Encoder.encode(ch).byteLength;
    if (used + bytes > maxBytes) {
      break;
    }
    out += ch;
    used += bytes;
  }
  return out;
}

export function sanitizeHolder(raw: string | null | undefined, fallback: string): string {
  const candidate = (raw ?? "").replace(CONTROL_CHAR_RE, " ").trim();
  const safeFallback = fallback.replace(CONTROL_CHAR_RE, " ").trim() || "bridge-customer";
  const text = candidate.length > 0 ? candidate : safeFallback;
  return truncateUtf8(text, 180).trim() || "bridge-customer";
}

export function sanitizeOrderId(raw: string | null | undefined): string | null {
  if (!raw) return null;
  const trimmed = raw.trim();
  if (
    trimmed.length === 0 ||
    utf8Encoder.encode(trimmed).byteLength > MAX_ORDER_ID_LEN ||
    /[\u0000-\u001f\u007f-\u009f]/.test(trimmed)
  ) {
    return null;
  }
  return trimmed;
}

export function parseStrictJson(rawText: string): Record<string, unknown> | null {
  try {
    const parsed: unknown = JSON.parse(rawText);
    if (parsed !== null && typeof parsed === "object" && !Array.isArray(parsed)) {
      return parsed as Record<string, unknown>;
    }
    return null;
  } catch {
    return null;
  }
}

export function asString(val: unknown): string | null {
  if (typeof val === "string") {
    const t = val.trim();
    return t.length > 0 ? t : null;
  }
  if (typeof val === "number" && Number.isFinite(val)) {
    return String(val);
  }
  return null;
}

export function asRecord(val: unknown): Record<string, unknown> | null {
  if (val !== null && typeof val === "object" && !Array.isArray(val)) {
    return val as Record<string, unknown>;
  }
  return null;
}
