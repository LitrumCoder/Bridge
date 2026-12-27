/**
 * Lemon Squeezy webhook verifier (`X-Signature` HMAC-SHA256 over raw body).
 */

import { hmacSha256Hex, timingSafeEqualHex } from "../crypto.ts";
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

const ISSUE_EVENTS = new Set([
  "order_created",
  "subscription_created",
  "subscription_payment_success",
]);

const BLOCKED_STATUSES = new Set(["refunded", "failed", "cancelled", "void"]);

export async function verifyLemonSqueezyWebhook(
  request: Request,
  rawBody: Uint8Array,
  rawText: string,
  secrets: WebhookProviderSecrets,
): Promise<ProviderOutcome> {
  const secret = secrets.lemonSqueezySecret?.trim();
  if (!secret) {
    return { kind: "reject", status: 503, reason: "Lemon Squeezy webhook secret is not configured" };
  }

  const providedSig = request.headers.get("x-signature")?.trim();
  if (!providedSig) {
    return { kind: "reject", status: 401, reason: "missing X-Signature header" };
  }

  const expectedSig = await hmacSha256Hex(secret, rawBody);
  if (!timingSafeEqualHex(expectedSig, providedSig)) {
    return { kind: "reject", status: 401, reason: "invalid Lemon Squeezy signature" };
  }

  const payload = parseStrictJson(rawText);
  if (!payload) {
    return { kind: "reject", status: 400, reason: "invalid JSON payload" };
  }

  const meta = asRecord(payload.meta);
  const data = asRecord(payload.data);
  const attrs = asRecord(data?.attributes);
  const eventName = asString(meta?.event_name);
  if (!eventName || !data || !attrs) {
    return { kind: "reject", status: 400, reason: "missing meta.event_name or data.attributes" };
  }

  if (!ISSUE_EVENTS.has(eventName)) {
    return { kind: "ignore", reason: `unhandled Lemon Squeezy event: ${eventName}` };
  }

  const status = asString(attrs.status)?.toLowerCase();
  if (status && BLOCKED_STATUSES.has(status)) {
    return { kind: "ignore", reason: `order status is ${status}` };
  }

  const customData = asRecord(meta?.custom_data);
  const firstOrderItem = asRecord(attrs.first_order_item);
  const orderId = sanitizeOrderId(asString(data.id) ?? asString(attrs.order_number));
  if (!orderId) {
    return { kind: "reject", status: 400, reason: "missing or invalid Lemon Squeezy order id" };
  }

  const email = asString(attrs.user_email) ?? asString(customData?.email);
  const holder = sanitizeHolder(asString(attrs.user_name) ?? email, `ls-customer-${orderId}`);

  const label = [
    asString(attrs.product_name),
    asString(attrs.variant_name),
    asString(firstOrderItem?.product_name),
    asString(firstOrderItem?.variant_name),
  ]
    .filter(Boolean)
    .join(" ");

  const plan = inferPlan(asString(customData?.plan), label);
  const intervalHint =
    asString(attrs.billing_interval) ??
    asString(customData?.interval) ??
    (eventName === "order_created" ? label : "yearly");
  const days = inferDurationDays(asString(customData?.days), intervalHint);
  const maxDevices = resolveMaxDevices(plan, asString(customData?.max_devices));

  return {
    kind: "issue",
    order: {
      provider: "lemon-squeezy",
      orderId,
      holder,
      email,
      plan,
      days,
      maxDevices,
      eventType: eventName,
    },
  };
}
