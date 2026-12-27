/**
 * Bidirectional cross-language cryptographic compatibility test between
 * TypeScript (`services/license-webhook`) and Rust (`crates/license` via `cargo xtask`).
 */

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { bytesToHex, hmacSha256Hex } from "../src/crypto.ts";
import { ConsoleEmailAdapter } from "../src/email.ts";
import { createWebhookHandler } from "../src/handler.ts";
import {
  exportEd25519PrivateKeyPem,
  exportEd25519PublicKeyRaw,
  generateEd25519KeyPair,
  verifyLicense,
} from "../src/license.ts";
import { MemoryOrderStore } from "../src/store.ts";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, "..", "..", "..");

function runCargoXtask(args: string[]): string {
  const out = execFileSync("cargo", ["xtask", ...args], {
    cwd: repoRoot,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  });
  return out.trim();
}

test("cross-language Ed25519 compatibility: TypeScript webhook <-> Rust crates/license", async () => {
  const kp = await generateEd25519KeyPair();
  const rawPub = await exportEd25519PublicKeyRaw(kp.publicKey);
  const pubHex = bytesToHex(rawPub);
  const pem = await exportEd25519PrivateKeyPem(kp.privateKey);

  const nowUnix = Math.floor(Date.now() / 1000);

  // 1. TypeScript webhook issues a license -> Rust `crates/license` verifies it!
  const handler = createWebhookHandler({
    signingKey: kp.privateKey,
    store: new MemoryOrderStore(),
    email: new ConsoleEmailAdapter(true),
    secrets: { lemonSqueezySecret: "cross_secret" },
    nowUnix: () => nowUnix,
    generateLicenseId: () => "lic_cross_ts_to_rust",
  });

  const body = JSON.stringify({
    meta: {
      event_name: "order_created",
      custom_data: { plan: "team", days: 180, max_devices: 20 },
    },
    data: {
      id: "ord_cross_1",
      attributes: {
        status: "paid",
        user_name: "Cross Test Studio",
        user_email: "cross@studio.example",
      },
    },
  });
  const sig = await hmacSha256Hex("cross_secret", body);
  const res = await handler(
    new Request("https://licenses.bridge.app/webhooks/lemon-squeezy", {
      method: "POST",
      headers: { "content-type": "application/json", "x-signature": sig },
      body,
    }),
  );
  assert.equal(res.status, 200);
  const issued = (await res.json()) as { license_key: string; expires_at: number };
  assert.ok(issued.license_key.startsWith("BRIDGE-PRO-"));

  // Rust `bridge_license::verify_with_public_key` (via `cargo xtask verify-license`) must accept the TS token!
  const rustVerifiedRaw = runCargoXtask([
    "verify-license",
    issued.license_key,
    "--pubkey-hex",
    pubHex,
    "--now",
    String(nowUnix + 60),
  ]);
  const rustVerified = JSON.parse(rustVerifiedRaw) as Record<string, unknown>;
  assert.equal(rustVerified.v, 1);
  assert.equal(rustVerified.plan, "team");
  assert.equal(rustVerified.holder, "Cross Test Studio");
  assert.equal(rustVerified.license_id, "lic_cross_ts_to_rust");
  assert.equal(rustVerified.max_devices, 20);
  assert.equal(rustVerified.expires_at, issued.expires_at);

  // 2. Rust `xtask sign-license` signs a license -> TypeScript `verifyLicense` verifies it!
  const tempDir = mkdtempSync(path.join(tmpdir(), "bridge-cross-license-"));
  try {
    const tempKeyPath = path.join(tempDir, "ephemeral-ed25519.pem");
    writeFileSync(tempKeyPath, pem, "utf8");

    const rustToken = runCargoXtask([
      "sign-license",
      "--plan",
      "pro",
      "--holder",
      "Rust Signed User",
      "--days",
      "365",
      "--license-id",
      "lic_cross_rust_to_ts",
      "--key-file",
      tempKeyPath,
    ]);
    assert.ok(rustToken.startsWith("BRIDGE-PRO-"));

    const tsVerified = await verifyLicense(rustToken, kp.publicKey, nowUnix + 60);
    assert.equal(tsVerified.v, 1);
    assert.equal(tsVerified.plan, "pro");
    assert.equal(tsVerified.holder, "Rust Signed User");
    assert.equal(tsVerified.license_id, "lic_cross_rust_to_ts");
    assert.equal(tsVerified.max_devices, 0);
    assert.ok(typeof tsVerified.expires_at === "number" && tsVerified.expires_at > nowUnix);
  } finally {
    rmSync(tempDir, { recursive: true, force: true });
  }
});
