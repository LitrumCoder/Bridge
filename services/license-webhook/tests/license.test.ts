import assert from "node:assert/strict";
import test from "node:test";

import { base64UrlDecode, base64UrlEncode } from "../src/base64url.ts";
import {
  LICENSE_PREFIX,
  SCHEMA_VERSION,
  encodePkcs8Pem,
  exportEd25519PrivateKeyPem,
  exportEd25519PublicKeyRaw,
  generateEd25519KeyPair,
  importEd25519PrivateKey,
  importEd25519PublicKey,
  signLicense,
  verifyLicense,
  type LicensePayload,
} from "../src/license.ts";

test("strict RFC 4648 base64url round-trips and rejects non-canonical inputs", () => {
  const samples: Array<[Uint8Array, string]> = [
    [new Uint8Array([]), ""],
    [new TextEncoder().encode("f"), "Zg"],
    [new TextEncoder().encode("fo"), "Zm8"],
    [new TextEncoder().encode("foo"), "Zm9v"],
    [new TextEncoder().encode("foobar"), "Zm9vYmFy"],
    [new Uint8Array([0xfb, 0xff, 0xbf]), "-_-_"],
  ];

  for (const [bytes, expected] of samples) {
    assert.equal(base64UrlEncode(bytes), expected);
    assert.deepEqual(base64UrlDecode(expected), bytes);
  }

  for (const bad of ["Zg==", "Zm8=", "A", "+/+/", "Zm9v\n", "Zh", "Zm9"]) {
    assert.throws(() => base64UrlDecode(bad), `expected reject for ${JSON.stringify(bad)}`);
  }
});

test("Ed25519 signLicense and verifyLicense handle Pro, Team, expiry, tampering, and PKCS#8 v2 PEM", async () => {
  const kp = await generateEd25519KeyPair();
  const rawPub = await exportEd25519PublicKeyRaw(kp.publicKey);
  const importedPub = await importEd25519PublicKey(rawPub);

  const now = 1_750_000_000;
  const proPayload: LicensePayload = {
    v: SCHEMA_VERSION,
    plan: "pro",
    holder: "Alice Studio <alice@example.com>",
    license_id: "lic_ts_001",
    issued_at: now - 60,
    max_devices: 0,
  };
  const token = await signLicense(proPayload, kp.privateKey);
  assert.ok(token.startsWith(LICENSE_PREFIX));
  const verified = await verifyLicense(token, importedPub, now);
  assert.deepEqual(verified, proPayload);

  // Team expiring license
  const teamPayload: LicensePayload = {
    v: SCHEMA_VERSION,
    plan: "team",
    holder: "Acme Corp",
    license_id: "lic_ts_team_01",
    issued_at: now - 10,
    expires_at: now + 3600,
    max_devices: 25,
  };
  const teamToken = await signLicense(teamPayload, kp.privateKey);
  assert.deepEqual(await verifyLicense(teamToken, importedPub, now), teamPayload);
  await assert.rejects(verifyLicense(teamToken, importedPub, now + 3600), /expired/i);

  // Tampered payload rejected
  const body = token.slice(LICENSE_PREFIX.length);
  const [payloadB64, sigB64] = body.split(".");
  assert.ok(payloadB64 && sigB64);
  const fakeB64 = base64UrlEncode(
    new TextEncoder().encode(JSON.stringify({ ...proPayload, holder: "Mallory" })),
  );
  await assert.rejects(
    verifyLicense(`${LICENSE_PREFIX}${fakeB64}.${sigB64}`, importedPub, now),
    /invalid license signature/i,
  );

  // Verify PKCS#8 v1 PEM round-trip AND PKCS#8 v2 (ring format) normalization
  const v1Pem = await exportEd25519PrivateKeyPem(kp.privateKey);
  const reimportedV1 = await importEd25519PrivateKey(v1Pem);
  const tokenV1 = await signLicense(proPayload, reimportedV1);
  assert.equal(tokenV1, token);

  const v1Der = new Uint8Array(await crypto.subtle.exportKey("pkcs8", kp.privateKey));
  assert.equal(v1Der.length, 48);
  const seed = v1Der.slice(16, 48);
  // Construct RFC 5958 PKCS#8 v2 DER (exact 83-byte structure produced by Rust `ring`)
  const v2Der = new Uint8Array([
    0x30, 0x51, 0x02, 0x01, 0x01, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
    ...seed,
    0x81, 0x21, 0x00,
    ...rawPub,
  ]);
  const v2Pem = encodePkcs8Pem(v2Der);
  const reimportedV2 = await importEd25519PrivateKey(v2Pem);
  const tokenV2 = await signLicense(proPayload, reimportedV2);
  assert.equal(tokenV2, token);
});
