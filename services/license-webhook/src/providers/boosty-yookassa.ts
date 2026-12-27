/**
 * YooKassa (ЮKassa) and Boosty payment notification verifiers.
 */

import { base64StdEncode } from "../base64url.ts";
import {
  hmacSha256Hex,
  timingSafeEqualHex,
  timingSafeEqualStrings,
  utf8Encode,
} from "../crypto.ts";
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

function stripSigPrefix(sig: string): string {
  return sig.replace(/^sha256=/i, "").trim();
}

async function verifySharedOrHmacAuth(
  request: Request,
  rawBody: Uint8Array,
  secret: string | undefined,
  basicAuthPair: string | undefined,
  sigHeaders: string[],
): Promise<{ configured: boolean; ok: boolean }> {
  const hasSecret = Boolean(secret && secret.trim().length > 0);
  const hasBasic = Boolean(basicAuthPair && basicAuthPair.trim().length > 0);
  if (!hasSecret && !hasBasic) {
    return { configured: false, ok: false };
  }

  if (hasSecret && secret) {
    const trimmedSecret = secret.trim();
    for (const hName of sigHeaders) {
      const provided = request.headers.get(hName)?.trim();
      if (provided) {
        const expected = await hmacSha256Hex(trimmedSecret, rawBody);
        if (timingSafeEqualHex(expected, stripSigPrefix(provided))) {
          return { configured: true, ok: true };
        }
      }
    }
    const directSecret = request.headers.get("x-webhook-secret")?.trim();
    if (directSecret && timingSafeEqualStrings(trimmedSecret, directSecret)) {
      return { configured: true, ok: true };
    }
    const authHeader = request.headers.get("authorization")?.trim();
    if (authHeader && authHeader.toLowerCase().startsWith("bearer ")) {
      const token = authHeader.slice(7).trim();
      if (timingSafeEqualStrings(trimmedSecret, token)) {
        return { configured: true, ok: true };
      }
    }
  }

  if (hasBasic && basicAuthPair) {
    const authHeader = request.headers.get("authorization")?.trim();
    if (authHeader && authHeader.toLowerCase().startsWith("basic ")) {
      const expectedB64 = base64StdEncode(utf8Encode(basicAuthPair.trim()));
      const providedB64 = authHeader.slice(6).trim();
      if (timingSafeEqualStrings(expectedB64, providedB64)) {
        return { configured: true, ok: true };
      }
    }
  }

  return { configured: true, ok: false };
}

/**
 * Verifies ЮKassa notifications (`event === "payment.succeeded"` & `object.status === "succeeded"`).
 */
export async function verifyYooKassaWebhook(
  request: Request,
  rawBody: Uint8Array,
  rawText: string,
  secrets: WebhookProviderSecrets,
): Promise<ProviderOutcome> {
  const auth = await verifySharedOrHmacAuth(
    request,
    rawBody,
    secrets.yookassaSecret,
    secrets.yookassaBasicAuth,
    ["x-yookassa-signature", "x-webhook-signature"],
  );
  if (!auth.configured) {
    return { kind: "reject", status: 503, reason: "YooKassa webhook auth is not configured" };
  }
  if (!auth.ok) {
    return { kind: "reject", status: 401, reason: "invalid YooKassa webhook credentials" };
  }

  const payload = parseStrictJson(rawText);
  if (!payload) {
    return { kind: "reject", status: 400, reason: "invalid JSON payload" };
  }

  const event = asString(payload.event);
  const obj = asRecord(payload.object);
  if (!event || !obj) {
    return { kind: "reject", status: 400, reason: "missing YooKassa event or object" };
  }

  if (event !== "payment.succeeded") {
    return { kind: "ignore", reason: `unhandled YooKassa event: ${event}` };
  }

  const status = asString(obj.status)?.toLowerCase();
  if (status !== "succeeded" || obj.paid === false) {
    return { kind: "ignore", reason: `YooKassa payment not succeeded (status=${status ?? "unknown"})` };
  }

  const orderId = sanitizeOrderId(asString(obj.id));
  if (!orderId) {
    return { kind: "reject", status: 400, reason: "missing or invalid YooKassa payment id" };
  }

  const metadata = asRecord(obj.metadata);
  const receipt = asRecord(obj.receipt);
  const customer = asRecord(receipt?.customer);

  const email = asString(metadata?.email) ?? asString(customer?.email);
  const holder = sanitizeHolder(
    asString(metadata?.holder) ?? asString(customer?.full_name) ?? email,
    `yookassa-${orderId}`,
  );
  const description = asString(obj.description);
  const plan = inferPlan(asString(metadata?.plan), description);
  const days = inferDurationDays(asString(metadata?.days), asString(metadata?.interval) ?? description);
  const maxDevices = resolveMaxDevices(plan, asString(metadata?.max_devices));

  return {
    kind: "issue",
    order: {
      provider: "yookassa",
      orderId,
      holder,
      email,
      plan,
      days,
      maxDevices,
      eventType: event,
    },
  };
}

/**
 * Verifies Boosty payment / subscription notifications.
 */
export async function verifyBoostyWebhook(
  request: Request,
  rawBody: Uint8Array,
  rawText: string,
  secrets: WebhookProviderSecrets,
): Promise<ProviderOutcome> {
  const auth = await verifySharedOrHmacAuth(
    request,
    rawBody,
    secrets.boostySecret,
    undefined,
    ["x-boosty-signature", "x-webhook-signature"],
  );
  if (!auth.configured) {
    return { kind: "reject", status: 503, reason: "Boosty webhook secret is not configured" };
  }
  if (!auth.ok) {
    return { kind: "reject", status: 401, reason: "invalid Boosty webhook signature" };
  }

  const payload = parseStrictJson(rawText);
  if (!payload) {
    return { kind: "reject", status: 400, reason: "invalid JSON payload" };
  }

  const event = asString(payload.event) ?? asString(payload.type) ?? "";
  const data = asRecord(payload.data) ?? asRecord(payload.object) ?? payload;
  const status = asString(data.status)?.toLowerCase() ?? asString(payload.status)?.toLowerCase();

  const isPaidEvent =
    event === "payment.succeeded" ||
    event === "subscription.paid" ||
    event === "donation.paid" ||
    status === "paid" ||
    status === "succeeded";

  if (!isPaidEvent || status === "refunded" || status === "failed" || status === "canceled") {
    return {
      kind: "ignore",
      reason: `Boosty notification not in paid state (event=${event || "none"}, status=${status ?? "none"})`,
    };
  }

  const orderId = sanitizeOrderId(
    asString(data.payment_id) ??
      asString(data.order_id) ??
      asString(data.id) ??
      asString(payload.id),
  );
  if (!orderId) {
    return { kind: "reject", status: 400, reason: "missing or invalid Boosty payment/order id" };
  }

  const user = asRecord(data.user) ?? asRecord(data.subscriber);
  const metadata = asRecord(data.metadata);
  const email = asString(metadata?.email) ?? asString(user?.email) ?? asString(data.email);
  const holder = sanitizeHolder(
    asString(metadata?.holder) ?? asString(user?.name) ?? asString(data.payer_name) ?? email,
    `boosty-${orderId}`,
  );
  const levelName = asString(data.level_name) ?? asString(data.tier_name) ?? asString(data.description);
  const plan = inferPlan(asString(metadata?.plan) ?? asString(data.plan), levelName);
  const days = inferDurationDays(
    asString(metadata?.days) ?? asString(data.days),
    asString(metadata?.interval) ?? asString(data.period) ?? levelName,
  );
  const maxDevices = resolveMaxDevices(plan, asString(metadata?.max_devices) ?? asString(data.max_devices));

  return {
    kind: "issue",
    order: {
      provider: "boosty",
      orderId,
      holder,
      email,
      plan,
      days,
      maxDevices,
      eventType: event || "payment.succeeded",
    },
  };
}
