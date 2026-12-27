/**
 * Portable Fetch API webhook router for automatic Bridge Ed25519 license issuance.
 *
 * Enforces:
 * - Hard 64 KiB body size limit (streaming cap, safe even without Content-Length).
 * - Provider-specific cryptographic signature verification (timing-safe).
 * - Strict idempotency by `provider:orderId` via `OrderStore` (no duplicate licenses or emails).
 * - Offline Ed25519 signing compatible byte-for-byte with Rust `crates/license`.
 */

import { randomLicenseId } from "./crypto.ts";
import type { EmailAdapter } from "./email.ts";
import {
  SCHEMA_VERSION,
  SECS_PER_DAY,
  signLicense,
  type LicensePayload,
} from "./license.ts";
import { verifyBoostyWebhook, verifyYooKassaWebhook } from "./providers/boosty-yookassa.ts";
import { verifyGumroadWebhook } from "./providers/gumroad.ts";
import { verifyLemonSqueezyWebhook } from "./providers/lemon-squeezy.ts";
import { verifyPaddleWebhook } from "./providers/paddle.ts";
import type {
  ProviderName,
  ProviderOutcome,
  WebhookProviderSecrets,
} from "./providers/types.ts";
import type { IssuedOrderRecord, OrderStore } from "./store.ts";

export const MAX_BODY_BYTES = 64 * 1024; // 64 KiB

export interface WebhookHandlerDeps {
  signingKey: CryptoKey;
  store: OrderStore;
  email: EmailAdapter;
  secrets: WebhookProviderSecrets;
  maxBodyBytes?: number;
  nowUnix?: () => number;
  generateLicenseId?: () => string;
}

const textDecoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

class BodyTooLargeError extends Error {
  constructor(limit: number) {
    super(`request body exceeds ${limit} byte limit`);
  }
}

class InvalidContentLengthError extends Error {
  constructor() {
    super("invalid content-length header");
  }
}

async function readBoundedBody(request: Request, maxBytes: number): Promise<Uint8Array> {
  const declaredLen = request.headers.get("content-length");
  if (declaredLen !== null) {
    const trimmed = declaredLen.trim();
    if (!/^\d+$/.test(trimmed)) {
      throw new InvalidContentLengthError();
    }
    const parsed = Number.parseInt(trimmed, 10);
    if (!Number.isSafeInteger(parsed) || parsed > maxBytes) {
      throw new BodyTooLargeError(maxBytes);
    }
  }
  if (!request.body) {
    return new Uint8Array(0);
  }
  const reader = request.body.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      if (!value) continue;
      total += value.byteLength;
      if (total > maxBytes) {
        await reader.cancel();
        throw new BodyTooLargeError(maxBytes);
      }
      chunks.push(value);
    }
  } finally {
    reader.releaseLock();
  }
  const combined = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    combined.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return combined;
}

function jsonResponse(body: Record<string, unknown>, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "content-type": "application/json; charset=utf-8",
      "cache-control": "no-store",
    },
  });
}

function routeToProvider(pathname: string): ProviderName | null {
  const normalized = pathname.replace(/\/+$/, "");
  switch (normalized) {
    case "/webhooks/lemon-squeezy":
      return "lemon-squeezy";
    case "/webhooks/gumroad":
      return "gumroad";
    case "/webhooks/paddle":
      return "paddle";
    case "/webhooks/yookassa":
      return "yookassa";
    case "/webhooks/boosty":
      return "boosty";
    default:
      return null;
  }
}

export function createWebhookHandler(deps: WebhookHandlerDeps): (request: Request) => Promise<Response> {
  const maxBodyBytes = deps.maxBodyBytes ?? MAX_BODY_BYTES;
  const getNowUnix = deps.nowUnix ?? (() => Math.floor(Date.now() / 1000));
  const genId = deps.generateLicenseId ?? randomLicenseId;
  const inFlight = new Map<string, Promise<IssuedOrderRecord>>();

  return async (request: Request): Promise<Response> => {
    let url: URL;
    try {
      url = new URL(request.url);
    } catch {
      return jsonResponse({ ok: false, error: "invalid request url" }, 400);
    }
    const pathname = url.pathname.replace(/\/+$/, "") || "/";

    if (request.method === "GET" && pathname === "/health") {
      return jsonResponse({ ok: true, service: "bridge-license-webhook" }, 200);
    }

    const provider = routeToProvider(pathname);
    if (!provider) {
      return jsonResponse({ ok: false, error: "not found" }, 404);
    }
    if (request.method !== "POST") {
      return jsonResponse({ ok: false, error: "method not allowed" }, 405);
    }

    let rawBody: Uint8Array;
    try {
      rawBody = await readBoundedBody(request, maxBodyBytes);
    } catch (err) {
      if (err instanceof BodyTooLargeError) {
        return jsonResponse({ ok: false, error: err.message }, 413);
      }
      if (err instanceof InvalidContentLengthError) {
        return jsonResponse({ ok: false, error: err.message }, 400);
      }
      return jsonResponse({ ok: false, error: "failed to read request body" }, 400);
    }

    let rawText: string;
    try {
      rawText = textDecoder.decode(rawBody);
    } catch {
      return jsonResponse({ ok: false, error: "request body must be valid UTF-8" }, 400);
    }

    const nowUnix = getNowUnix();
    let outcome: ProviderOutcome;
    switch (provider) {
      case "lemon-squeezy":
        outcome = await verifyLemonSqueezyWebhook(request, rawBody, rawText, deps.secrets);
        break;
      case "gumroad":
        outcome = await verifyGumroadWebhook(request, rawBody, rawText, deps.secrets);
        break;
      case "paddle":
        outcome = await verifyPaddleWebhook(request, rawBody, rawText, deps.secrets, nowUnix);
        break;
      case "yookassa":
        outcome = await verifyYooKassaWebhook(request, rawBody, rawText, deps.secrets);
        break;
      case "boosty":
        outcome = await verifyBoostyWebhook(request, rawBody, rawText, deps.secrets);
        break;
    }

    if (outcome.kind === "reject") {
      return jsonResponse({ ok: false, error: outcome.reason }, outcome.status);
    }
    if (outcome.kind === "ignore") {
      return jsonResponse({ ok: true, ignored: true, reason: outcome.reason }, 200);
    }

    const { order } = outcome;
    const orderKey = `${order.provider}:${order.orderId}`;

    const duplicateResponse = (existing: IssuedOrderRecord) =>
      jsonResponse(
        {
          ok: true,
          duplicate: true,
          provider: existing.provider,
          order_id: existing.orderId,
          license_id: existing.licenseId,
          license_key: existing.licenseKey,
          plan: existing.plan,
          holder: existing.holder,
          expires_at: existing.expiresAt,
          max_devices: existing.maxDevices,
          email_sent: false,
        },
        200,
      );

    // Coalesce concurrent identical webhook deliveries before awaiting `store.get`
    // so two simultaneous requests cannot both miss the store and double-issue.
    const pending = inFlight.get(orderKey);
    if (pending) {
      const existing = await pending;
      return duplicateResponse(existing);
    }

    let resolvePending!: (record: IssuedOrderRecord) => void;
    let rejectPending!: (err: unknown) => void;
    const gate = new Promise<IssuedOrderRecord>((resolve, reject) => {
      resolvePending = resolve;
      rejectPending = reject;
    });
    gate.catch(() => {});
    inFlight.set(orderKey, gate);

    let record: IssuedOrderRecord;
    try {
      // Idempotency check: never issue a duplicate license or send a duplicate email.
      const existing = await deps.store.get(orderKey);
      if (existing) {
        resolvePending(existing);
        return duplicateResponse(existing);
      }

      const licenseId = genId();
      const expiresAt =
        order.days !== null ? nowUnix + order.days * SECS_PER_DAY : undefined;

      const payload: LicensePayload = {
        v: SCHEMA_VERSION,
        plan: order.plan,
        holder: order.holder,
        license_id: licenseId,
        issued_at: nowUnix,
        ...(expiresAt !== undefined ? { expires_at: expiresAt } : {}),
        max_devices: order.maxDevices,
      };

      const licenseKey = await signLicense(payload, deps.signingKey);

      record = {
        orderKey,
        provider: order.provider,
        orderId: order.orderId,
        licenseId,
        licenseKey,
        plan: order.plan,
        holder: order.holder,
        email: order.email,
        issuedAt: nowUnix,
        expiresAt: expiresAt ?? null,
        maxDevices: order.maxDevices,
      };
      await deps.store.put(orderKey, record);
      resolvePending(record);
    } catch (err) {
      rejectPending(err);
      throw err;
    } finally {
      inFlight.delete(orderKey);
    }

    let emailSent = false;
    let emailError: string | undefined;
    if (order.email) {
      try {
        const res = await deps.email.sendLicenseEmail({
          to: order.email,
          holder: order.holder,
          plan: order.plan,
          licenseId: record.licenseId,
          licenseKey: record.licenseKey,
          expiresAt: record.expiresAt,
          orderId: order.orderId,
          provider: order.provider,
        });
        emailSent = res.sent;
      } catch {
        emailError = "email delivery failed";
      }
    }

    return jsonResponse(
      {
        ok: true,
        duplicate: false,
        provider: record.provider,
        order_id: record.orderId,
        license_id: record.licenseId,
        license_key: record.licenseKey,
        plan: record.plan,
        holder: record.holder,
        expires_at: record.expiresAt,
        max_devices: record.maxDevices,
        email_sent: emailSent,
        ...(emailError ? { email_error: emailError } : {}),
      },
      200,
    );
  };
}
