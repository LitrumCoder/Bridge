/**
 * Paddle Billing webhook verifier (`Paddle-Signature: ts=...;h1=...` with anti-replay timestamp check).
 */

import { hmacSha256Hex, timingSafeEqualHex, utf8Encode } from "../crypto.ts";
import {
  asRecord,
  asString,
  inferDurationDays,
  inferPlan,
  parseStrictJson,
  resolveMaxDevices,
  sanitizeHolder,
  sanitizeOrderId,
  type ProviderOutcome,
  type WebhookProviderSecrets,
} from "./types.ts";

const ISSUE_EVENTS = new Set(["transaction.completed", "subscription.activated"]);
const DEFAULT_MAX_AGE_SECS = 300;
const MAX_PADDLE_HASHES = 8;

interface ParsedPaddleSignature {
  ts: number;
  tsRaw: string;
  hashes: string[];
}

export function parsePaddleSignatureHeader(header: string): ParsedPaddleSignature | null {
  let tsRaw: string | null = null;
  const hashes: string[] = [];

  for (const part of header.split(";")) {
    const trimmed = part.trim();
    if (!trimmed) continue;
    const eq = trimmed.indexOf("=");
    if (eq <= 0) return null;
    const key = trimmed.slice(0, eq).trim();
    const val = trimmed.slice(eq + 1).trim();
    if (!val) return null;
    if (key === "ts") {
      if (tsRaw !== null) return null;
      tsRaw = val;
    } else if (key === "h1") {
      if (hashes.length >= MAX_PADDLE_HASHES) return null;
      hashes.push(val);
    }
  }

  if (!tsRaw || !/^\d+$/.test(tsRaw) || hashes.length === 0) {
    return null;
  }
  const ts = Number.parseInt(tsRaw, 10);
  if (!Number.isSafeInteger(ts) || ts <= 0) {
    return null;
  }
  return { ts, tsRaw, hashes };
}

export async function verifyPaddleWebhook(
  request: Request,
  rawBody: Uint8Array,
  rawText: string,
  secrets: WebhookProviderSecrets,
  nowUnix: number,
): Promise<ProviderOutcome> {
  const secret = secrets.paddleSecret?.trim();
  if (!secret) {
    return { kind: "reject", status: 503, reason: "Paddle webhook secret is not configured" };
  }

  const sigHeader = request.headers.get("paddle-signature")?.trim();
  if (!sigHeader) {
    return { kind: "reject", status: 401, reason: "missing Paddle-Signature header" };
  }

  const parsedSig = parsePaddleSignatureHeader(sigHeader);
  if (!parsedSig) {
    return { kind: "reject", status: 401, reason: "malformed Paddle-Signature header" };
  }

  const maxAge = secrets.paddleMaxAgeSecs ?? DEFAULT_MAX_AGE_SECS;
  if (Math.abs(nowUnix - parsedSig.ts) > maxAge) {
    return {
      kind: "reject",
      status: 401,
      reason: `Paddle webhook timestamp outside freshness window (${maxAge}s)`,
    };
  }

  const prefixBytes = utf8Encode(`${parsedSig.tsRaw}:`);
  const signedPayload = new Uint8Array(prefixBytes.byteLength + rawBody.byteLength);
  signedPayload.set(prefixBytes, 0);
  signedPayload.set(rawBody, prefixBytes.byteLength);
  const expectedHash = await hmacSha256Hex(secret, signedPayload);
  const signatureValid = parsedSig.hashes.some((h) => timingSafeEqualHex(expectedHash, h));
  if (!signatureValid) {
    return { kind: "reject", status: 401, reason: "invalid Paddle signature" };
  }

  const payload = parseStrictJson(rawText);
  if (!payload) {
    return { kind: "reject", status: 400, reason: "invalid JSON payload" };
  }

  const eventType = asString(payload.event_type);
  const data = asRecord(payload.data);
  if (!eventType || !data) {
    return { kind: "reject", status: 400, reason: "missing event_type or data" };
  }

  if (!ISSUE_EVENTS.has(eventType)) {
    return { kind: "ignore", reason: `unhandled Paddle event: ${eventType}` };
  }

  const orderId = sanitizeOrderId(asString(data.id));
  if (!orderId) {
    return { kind: "reject", status: 400, reason: "missing or invalid Paddle transaction/subscription id" };
  }

  const customData = asRecord(data.custom_data);
  const customer = asRecord(data.customer);
  const billingCycle = asRecord(data.billing_cycle);
  const items = Array.isArray(data.items) ? data.items : [];
  const firstItem = items.length > 0 ? asRecord(items[0]) : null;
  const firstPrice = asRecord(firstItem?.price);
  const firstProduct = asRecord(firstItem?.product);

  const email =
    asString(customer?.email) ??
    asString(customData?.email) ??
    asString(data.customer_email);
  const holder = sanitizeHolder(
    asString(customer?.name) ?? asString(customData?.holder) ?? email,
    `paddle-${orderId}`,
  );

  const label = [
    asString(firstProduct?.name),
    asString(firstPrice?.description),
    asString(firstPrice?.name),
  ]
    .filter(Boolean)
    .join(" ");

  const plan = inferPlan(asString(customData?.plan), label);
  const intervalHint =
    asString(billingCycle?.interval) ??
    asString(asRecord(firstPrice?.billing_cycle)?.interval) ??
    asString(customData?.interval) ??
    label;
  const days = inferDurationDays(asString(customData?.days), intervalHint);
  const maxDevices = resolveMaxDevices(plan, asString(customData?.max_devices));

  return {
    kind: "issue",
    order: {
      provider: "paddle",
      orderId,
      holder,
      email,
      plan,
      days,
      maxDevices,
      eventType,
    },
  };
}
