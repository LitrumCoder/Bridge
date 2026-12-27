/**
 * Gumroad Ping webhook verifier (secret token/HMAC + seller_id & optional product_id verification).
 */

import { hmacSha256Hex, timingSafeEqualHex, timingSafeEqualStrings } from "../crypto.ts";
import {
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

function parseGumroadBody(
  request: Request,
  rawText: string,
): Record<string, string> | null {
  const ct = (request.headers.get("content-type") ?? "").toLowerCase();
  if (ct.includes("application/json")) {
    const obj = parseStrictJson(rawText);
    if (!obj) return null;
    const out: Record<string, string> = {};
    for (const [k, v] of Object.entries(obj)) {
      const str = asString(v);
      if (str !== null) out[k] = str;
    }
    return out;
  }

  // Gumroad's standard Ping payload is application/x-www-form-urlencoded.
  if (rawText.trim().startsWith("{")) {
    const obj = parseStrictJson(rawText);
    if (!obj) return null;
    const out: Record<string, string> = {};
    for (const [k, v] of Object.entries(obj)) {
      const str = asString(v);
      if (str !== null) out[k] = str;
    }
    return out;
  }

  const params = new URLSearchParams(rawText);
  const out: Record<string, string> = {};
  for (const [k, v] of params.entries()) {
    out[k] = v;
  }
  return Object.keys(out).length > 0 ? out : null;
}

export async function verifyGumroadWebhook(
  request: Request,
  rawBody: Uint8Array,
  rawText: string,
  secrets: WebhookProviderSecrets,
): Promise<ProviderOutcome> {
  const secretToken = secrets.gumroadToken?.trim();
  if (!secretToken) {
    return { kind: "reject", status: 503, reason: "Gumroad webhook token is not configured" };
  }

  const url = new URL(request.url);
  const providedSig = request.headers.get("x-gumroad-signature")?.trim();
  const providedToken =
    request.headers.get("x-gumroad-token")?.trim() ?? url.searchParams.get("token")?.trim();

  let authOk = false;
  if (providedSig) {
    const expectedSig = await hmacSha256Hex(secretToken, rawBody);
    authOk = timingSafeEqualHex(expectedSig, providedSig);
  } else if (providedToken) {
    authOk = timingSafeEqualStrings(secretToken, providedToken);
  }

  if (!authOk) {
    return { kind: "reject", status: 401, reason: "invalid or missing Gumroad webhook secret" };
  }

  const fields = parseGumroadBody(request, rawText);
  if (!fields) {
    return { kind: "reject", status: 400, reason: "invalid Gumroad webhook body" };
  }

  const expectedSellerId = secrets.gumroadSellerId?.trim();
  if (expectedSellerId) {
    const sellerId = fields.seller_id?.trim() ?? "";
    if (!timingSafeEqualStrings(expectedSellerId, sellerId)) {
      return { kind: "reject", status: 403, reason: "Gumroad seller_id mismatch" };
    }
  }

  const allowedProducts = secrets.gumroadProductIds?.filter((p) => p.trim().length > 0) ?? [];
  if (allowedProducts.length > 0) {
    const productId = fields.product_id?.trim() ?? "";
    const matched = allowedProducts.some((allowed) =>
      timingSafeEqualStrings(allowed.trim(), productId),
    );
    if (!matched) {
      return { kind: "reject", status: 403, reason: "Gumroad product_id is not authorized" };
    }
  }

  if (fields.refunded === "true" || fields.disputed === "true") {
    return { kind: "ignore", reason: "Gumroad sale is refunded or disputed" };
  }

  const orderId = sanitizeOrderId(fields.sale_id);
  if (!orderId) {
    return { kind: "reject", status: 400, reason: "missing or invalid Gumroad sale_id" };
  }

  const email = asString(fields.email);
  const holder = sanitizeHolder(
    asString(fields.full_name) ?? asString(fields.purchaser_name) ?? email,
    `gumroad-${orderId}`,
  );
  const label = [fields.product_name, fields.variants, fields.tier].filter(Boolean).join(" ");
  const plan = inferPlan(fields.plan, label);
  const days = inferDurationDays(fields.days, fields.recurrence ?? label);
  const maxDevices = resolveMaxDevices(plan, fields.max_devices);

  return {
    kind: "issue",
    order: {
      provider: "gumroad",
      orderId,
      holder,
      email,
      plan,
      days,
      maxDevices,
      eventType: "sale",
    },
  };
}
