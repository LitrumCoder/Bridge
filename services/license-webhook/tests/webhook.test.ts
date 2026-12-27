import assert from "node:assert/strict";
import type { AddressInfo } from "node:net";
import test from "node:test";

import { base64StdEncode } from "../src/base64url.ts";
import { hmacSha256Hex, utf8Encode } from "../src/crypto.ts";
import {
  ConsoleEmailAdapter,
  ResendEmailAdapter,
  SmtpWebhookAdapter,
} from "../src/email.ts";
import { createWebhookHandler, MAX_BODY_BYTES } from "../src/handler.ts";
import {
  exportEd25519PrivateKeyPem,
  generateEd25519KeyPair,
  verifyLicense,
} from "../src/license.ts";
import { createNodeServer } from "../src/node-server.ts";
import { KvOrderStore, MemoryOrderStore, type KvNamespaceLike } from "../src/store.ts";
import { handleWorkerFetch } from "../src/worker.ts";

const FIXED_NOW = 1_760_000_000;

async function setupFixture() {
  const kp = await generateEd25519KeyPair();
  const store = new MemoryOrderStore();
  const email = new ConsoleEmailAdapter(true);
  const secrets = {
    lemonSqueezySecret: "ls_secret_test",
    gumroadToken: "gr_token_test",
    gumroadSellerId: "seller_bridge_1",
    gumroadProductIds: ["prod_pro_01", "prod_team_01"],
    paddleSecret: "pdl_secret_test",
    paddleMaxAgeSecs: 300,
    yookassaSecret: "yk_hmac_secret",
    yookassaBasicAuth: "123456:yk_api_key",
    boostySecret: "boosty_secret_test",
  };
  let seq = 0;
  const handler = createWebhookHandler({
    signingKey: kp.privateKey,
    store,
    email,
    secrets,
    nowUnix: () => FIXED_NOW,
    generateLicenseId: () => `lic_seq_${++seq}`,
  });
  return { kp, store, email, secrets, handler };
}

test("Lemon Squeezy webhook verifies HMAC, issues license, and enforces idempotency", async () => {
  const { kp, email, secrets, handler } = await setupFixture();
  const body = JSON.stringify({
    meta: {
      event_name: "order_created",
      custom_data: { plan: "pro", interval: "lifetime" },
    },
    data: {
      id: "ord_ls_9001",
      attributes: {
        status: "paid",
        user_name: "Ivan Petrov",
        user_email: "ivan@example.com",
        first_order_item: { product_name: "Bridge Pro Lifetime" },
      },
    },
  });
  const sig = await hmacSha256Hex(secrets.lemonSqueezySecret, body);

  // Invalid signature rejected with 401
  const badRes = await handler(
    new Request("https://licenses.bridge.app/webhooks/lemon-squeezy", {
      method: "POST",
      headers: { "content-type": "application/json", "x-signature": "00".repeat(32) },
      body,
    }),
  );
  assert.equal(badRes.status, 401);

  // Valid request issues license and sends 1 email
  const res1 = await handler(
    new Request("https://licenses.bridge.app/webhooks/lemon-squeezy", {
      method: "POST",
      headers: { "content-type": "application/json", "x-signature": sig },
      body,
    }),
  );
  assert.equal(res1.status, 200);
  const json1 = (await res1.json()) as Record<string, unknown>;
  assert.equal(json1.ok, true);
  assert.equal(json1.duplicate, false);
  assert.equal(json1.email_sent, true);
  assert.equal(email.sent.length, 1);

  const verified = await verifyLicense(String(json1.license_key), kp.publicKey, FIXED_NOW);
  assert.equal(verified.plan, "pro");
  assert.equal(verified.holder, "Ivan Petrov");
  assert.equal(verified.expires_at, undefined);
  assert.equal(verified.max_devices, 0);

  // Duplicate webhook returns exact same license key and does NOT resend email
  const res2 = await handler(
    new Request("https://licenses.bridge.app/webhooks/lemon-squeezy", {
      method: "POST",
      headers: { "content-type": "application/json", "x-signature": sig },
      body,
    }),
  );
  assert.equal(res2.status, 200);
  const json2 = (await res2.json()) as Record<string, unknown>;
  assert.equal(json2.duplicate, true);
  assert.equal(json2.license_key, json1.license_key);
  assert.equal(json2.email_sent, false);
  assert.equal(email.sent.length, 1);
});

test("Gumroad webhook checks secret token, seller_id, and product_id allowlist", async () => {
  const { kp, email, secrets, handler } = await setupFixture();
  const form = new URLSearchParams({
    seller_id: "seller_bridge_1",
    product_id: "prod_team_01",
    product_name: "Bridge Team (15 seats)",
    sale_id: "sale_gr_77",
    email: "ops@acme.io",
    full_name: "Acme Ops",
    recurrence: "yearly",
    max_devices: "15",
  }).toString();

  // Wrong token -> 401
  const wrongToken = await handler(
    new Request("https://licenses.bridge.app/webhooks/gumroad?token=wrong", {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: form,
    }),
  );
  assert.equal(wrongToken.status, 401);

  // Wrong seller_id -> 403
  const wrongSeller = await handler(
    new Request(`https://licenses.bridge.app/webhooks/gumroad?token=${secrets.gumroadToken}`, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: form.replace("seller_bridge_1", "impostor_seller"),
    }),
  );
  assert.equal(wrongSeller.status, 403);

  // Unauthorized product_id -> 403
  const wrongProduct = await handler(
    new Request(`https://licenses.bridge.app/webhooks/gumroad?token=${secrets.gumroadToken}`, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: form.replace("prod_team_01", "prod_unknown"),
    }),
  );
  assert.equal(wrongProduct.status, 403);

  // Valid form Ping -> issues Team license for 365 days with 15 devices
  const okRes = await handler(
    new Request(`https://licenses.bridge.app/webhooks/gumroad?token=${secrets.gumroadToken}`, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: form,
    }),
  );
  assert.equal(okRes.status, 200);
  const json = (await okRes.json()) as Record<string, unknown>;
  const verified = await verifyLicense(String(json.license_key), kp.publicKey, FIXED_NOW);
  assert.equal(verified.plan, "team");
  assert.equal(verified.max_devices, 15);
  assert.equal(verified.expires_at, FIXED_NOW + 365 * 86_400);
  assert.equal(email.sent.length, 1);
});

test("Paddle webhook verifies ts;h1 HMAC and blocks stale replay timestamps", async () => {
  const { kp, secrets, handler } = await setupFixture();
  const body = JSON.stringify({
    event_type: "transaction.completed",
    data: {
      id: "txn_pdl_42",
      customer: { email: "dev@studio.org", name: "Studio Dev" },
      custom_data: { plan: "pro", days: 365 },
    },
  });

  // Stale timestamp (> 300s old) rejected even with valid HMAC!
  const staleTs = FIXED_NOW - 600;
  const staleH1 = await hmacSha256Hex(secrets.paddleSecret, `${staleTs}:${body}`);
  const staleRes = await handler(
    new Request("https://licenses.bridge.app/webhooks/paddle", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "paddle-signature": `ts=${staleTs};h1=${staleH1}`,
      },
      body,
    }),
  );
  assert.equal(staleRes.status, 401);

  // Fresh timestamp with valid HMAC succeeds
  const freshTs = FIXED_NOW - 30;
  const freshH1 = await hmacSha256Hex(secrets.paddleSecret, `${freshTs}:${body}`);
  const okRes = await handler(
    new Request("https://licenses.bridge.app/webhooks/paddle", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "paddle-signature": `ts=${freshTs};h1=${freshH1}`,
      },
      body,
    }),
  );
  assert.equal(okRes.status, 200);
  const json = (await okRes.json()) as Record<string, unknown>;
  const verified = await verifyLicense(String(json.license_key), kp.publicKey, FIXED_NOW);
  assert.equal(verified.plan, "pro");
  assert.equal(verified.holder, "Studio Dev");
  assert.equal(verified.expires_at, FIXED_NOW + 365 * 86_400);
});

test("YooKassa and Boosty webhooks validate credentials and payment.succeeded status", async () => {
  const { kp, secrets, handler } = await setupFixture();

  // YooKassa with HTTP Basic Auth and payment.succeeded
  const ykBody = JSON.stringify({
    type: "notification",
    event: "payment.succeeded",
    object: {
      id: "2d9f8a10-000f-5000-8000-100000000001",
      status: "succeeded",
      paid: true,
      description: "Bridge Pro Annual",
      metadata: {
        plan: "pro",
        days: "365",
        email: "alex@ru.example",
        holder: "Alexey",
      },
    },
  });
  const basic = base64StdEncode(utf8Encode(secrets.yookassaBasicAuth));
  const ykRes = await handler(
    new Request("https://licenses.bridge.app/webhooks/yookassa", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        authorization: `Basic ${basic}`,
      },
      body: ykBody,
    }),
  );
  assert.equal(ykRes.status, 200);
  const ykJson = (await ykRes.json()) as Record<string, unknown>;
  const ykVerified = await verifyLicense(String(ykJson.license_key), kp.publicKey, FIXED_NOW);
  assert.equal(ykVerified.holder, "Alexey");
  assert.equal(ykVerified.plan, "pro");

  // YooKassa non-succeeded event is safely ignored
  const ykCanceled = JSON.stringify({
    type: "notification",
    event: "payment.canceled",
    object: { id: "yk_cancel_1", status: "canceled", paid: false },
  });
  const ykCancelRes = await handler(
    new Request("https://licenses.bridge.app/webhooks/yookassa", {
      method: "POST",
      headers: { "content-type": "application/json", authorization: `Basic ${basic}` },
      body: ykCanceled,
    }),
  );
  assert.equal(ykCancelRes.status, 200);
  assert.equal(((await ykCancelRes.json()) as Record<string, unknown>).ignored, true);

  // Boosty with X-Boosty-Signature HMAC-SHA256
  const boostyBody = JSON.stringify({
    event: "payment.succeeded",
    data: {
      payment_id: "bst_998",
      status: "paid",
      level_name: "Bridge Pro Lifetime",
      user: { name: "Dmitry", email: "dmitry@example.com" },
    },
  });
  const boostySig = await hmacSha256Hex(secrets.boostySecret, boostyBody);
  const boostyRes = await handler(
    new Request("https://licenses.bridge.app/webhooks/boosty", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-boosty-signature": `sha256=${boostySig}`,
      },
      body: boostyBody,
    }),
  );
  assert.equal(boostyRes.status, 200);
  const boostyJson = (await boostyRes.json()) as Record<string, unknown>;
  const boostyVerified = await verifyLicense(String(boostyJson.license_key), kp.publicKey, FIXED_NOW);
  assert.equal(boostyVerified.holder, "Dmitry");
  assert.equal(boostyVerified.expires_at, undefined);
});

test("enforces 64 KiB body cap, strict JSON validation, health check, KV store, email adapters, and Node HTTP server", async () => {
  const { kp, secrets, handler } = await setupFixture();

  // Health probe
  const health = await handler(new Request("https://licenses.bridge.app/health"));
  assert.equal(health.status, 200);

  // Oversized body (> 64 KiB) rejected with 413
  const huge = "x".repeat(MAX_BODY_BYTES + 10);
  const hugeRes = await handler(
    new Request("https://licenses.bridge.app/webhooks/lemon-squeezy", {
      method: "POST",
      headers: { "x-signature": "00".repeat(32) },
      body: huge,
    }),
  );
  assert.equal(hugeRes.status, 413);

  // Invalid JSON with valid signature rejected with 400
  const badJson = "{not valid json";
  const badJsonSig = await hmacSha256Hex(secrets.lemonSqueezySecret, badJson);
  const badJsonRes = await handler(
    new Request("https://licenses.bridge.app/webhooks/lemon-squeezy", {
      method: "POST",
      headers: { "content-type": "application/json", "x-signature": badJsonSig },
      body: badJson,
    }),
  );
  assert.equal(badJsonRes.status, 400);

  // KvOrderStore + Cloudflare Worker entrypoint test
  const kvMap = new Map<string, string>();
  const fakeKv: KvNamespaceLike = {
    async get(k) {
      return kvMap.get(k) ?? null;
    },
    async put(k, v) {
      kvMap.set(k, v);
    },
  };
  const pem = await exportEd25519PrivateKeyPem(kp.privateKey);
  const lsBody = JSON.stringify({
    meta: { event_name: "order_created" },
    data: {
      id: "ord_worker_1",
      attributes: { status: "paid", user_name: "Worker Buyer", user_email: "w@example.com" },
    },
  });
  const lsSig = await hmacSha256Hex("worker_ls_secret", lsBody);
  const workerRes = await handleWorkerFetch(
    new Request("https://worker.example/webhooks/lemon-squeezy", {
      method: "POST",
      headers: { "content-type": "application/json", "x-signature": lsSig },
      body: lsBody,
    }),
    {
      LICENSE_SIGNING_PRIVATE_KEY_PEM: pem,
      LICENSE_ORDERS: fakeKv,
      LEMON_SQUEEZY_WEBHOOK_SECRET: "worker_ls_secret",
    },
  );
  assert.equal(workerRes.status, 200);
  assert.equal(kvMap.size, 1);
  const kvStore = new KvOrderStore(fakeKv);
  assert.ok(await kvStore.get("lemon-squeezy:ord_worker_1"));

  // Resend & SmtpWebhook adapters format requests cleanly
  const capturedCalls: Array<{ url: string; init: RequestInit }> = [];
  const mockFetch = (async (input: string | URL | Request, init?: RequestInit) => {
    capturedCalls.push({ url: String(input), init: init ?? {} });
    return new Response(JSON.stringify({ id: "email_123" }), { status: 200 });
  }) as typeof fetch;

  const resend = new ResendEmailAdapter("re_test_key", "Bridge <noreply@bridge.app>", mockFetch);
  const rRes = await resend.sendLicenseEmail({
    to: "buyer@example.com",
    holder: "Buyer <script>",
    plan: "pro",
    licenseId: "lic_1",
    licenseKey: "BRIDGE-PRO-a.b",
    expiresAt: null,
    orderId: "ord_1",
    provider: "paddle",
  });
  assert.equal(rRes.sent, true);
  assert.equal(rRes.messageId, "email_123");
  assert.ok(String(capturedCalls[0]?.init.body).includes("&lt;script&gt;"));

  const smtp = new SmtpWebhookAdapter("https://smtp.internal/send", "Bridge <noreply@bridge.app>", "tok", mockFetch);
  const sRes = await smtp.sendLicenseEmail({
    to: "buyer@example.com",
    holder: "Buyer",
    plan: "team",
    licenseId: "lic_2",
    licenseKey: "BRIDGE-PRO-c.d",
    expiresAt: FIXED_NOW + 86_400,
    orderId: "ord_2",
    provider: "yookassa",
  });
  assert.equal(sRes.sent, true);
  assert.equal(capturedCalls.length, 2);

  // Node HTTP server end-to-end test
  const server = createNodeServer({
    signingKey: kp.privateKey,
    store: new MemoryOrderStore(),
    email: new ConsoleEmailAdapter(true),
    secrets,
    nowUnix: () => FIXED_NOW,
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", () => resolve()));
  try {
    const addr = server.address() as AddressInfo;
    const httpHealth = await fetch(`http://127.0.0.1:${addr.port}/health`);
    assert.equal(httpHealth.status, 200);
    const httpBody = (await httpHealth.json()) as Record<string, unknown>;
    assert.equal(httpBody.ok, true);
  } finally {
    await new Promise<void>((resolve, reject) =>
      server.close((err) => (err ? reject(err) : resolve())),
    );
  }
});
