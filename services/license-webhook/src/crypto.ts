/**
 * WebCrypto HMAC-SHA256, timing-safe comparison, and hex utilities.
 * Portable across Cloudflare Workers and Node 22+.
 */

const textEncoder = new TextEncoder();

export function toBufferSource(bytes: Uint8Array): Uint8Array<ArrayBuffer> {
  const copy = new Uint8Array(new ArrayBuffer(bytes.byteLength));
  copy.set(bytes);
  return copy;
}

export function utf8Encode(text: string): Uint8Array<ArrayBuffer> {
  return toBufferSource(textEncoder.encode(text));
}

export function bytesToHex(bytes: Uint8Array): string {
  let out = "";
  for (let i = 0; i < bytes.length; i++) {
    out += (bytes[i] ?? 0).toString(16).padStart(2, "0");
  }
  return out;
}

export function hexToBytes(hex: string): Uint8Array | null {
  const trimmed = hex.trim();
  if (trimmed.length === 0 || trimmed.length % 2 !== 0) {
    return null;
  }
  const out = new Uint8Array(trimmed.length / 2);
  for (let i = 0; i < trimmed.length; i += 2) {
    const byte = Number.parseInt(trimmed.slice(i, i + 2), 16);
    if (Number.isNaN(byte) || !/^[0-9a-fA-F]{2}$/.test(trimmed.slice(i, i + 2))) {
      return null;
    }
    out[i / 2] = byte;
  }
  return out;
}

/**
 * Constant-time byte array equality check.
 * Does not short-circuit on mismatching content; returns false when lengths differ.
 */
export function timingSafeEqualBytes(a: Uint8Array, b: Uint8Array): boolean {
  const maxLen = Math.max(a.length, b.length);
  let diff = a.length ^ b.length;
  for (let i = 0; i < maxLen; i++) {
    diff |= (a[i % Math.max(a.length, 1)] ?? 0) ^ (b[i % Math.max(b.length, 1)] ?? 0);
  }
  return diff === 0;
}

export function timingSafeEqualStrings(a: string, b: string): boolean {
  return timingSafeEqualBytes(utf8Encode(a), utf8Encode(b));
}

export function timingSafeEqualHex(expectedHex: string, providedHex: string): boolean {
  const a = hexToBytes(expectedHex);
  const b = hexToBytes(providedHex);
  if (!a || !b) {
    return false;
  }
  return timingSafeEqualBytes(a, b);
}

export async function hmacSha256(
  secret: string,
  message: Uint8Array | string,
): Promise<Uint8Array> {
  const key = await crypto.subtle.importKey(
    "raw",
    utf8Encode(secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const data = typeof message === "string" ? utf8Encode(message) : toBufferSource(message);
  const sig = await crypto.subtle.sign("HMAC", key, data);
  return new Uint8Array(sig);
}

export async function hmacSha256Hex(
  secret: string,
  message: Uint8Array | string,
): Promise<string> {
  return bytesToHex(await hmacSha256(secret, message));
}

export function randomLicenseId(): string {
  const buf = new Uint8Array(8);
  crypto.getRandomValues(buf);
  return `lic_${bytesToHex(buf)}`;
}
