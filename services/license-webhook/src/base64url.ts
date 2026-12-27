/**
 * Strict RFC 4648 §5 base64url (no padding) and standard base64 helpers.
 * Pure TypeScript with zero Node-only dependencies (works in Cloudflare Workers and Node 22+).
 */

const URL_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const STD_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

export function base64UrlEncode(input: Uint8Array): string {
  if (input.length === 0) return "";
  let out = "";
  let i = 0;
  for (; i + 2 < input.length; i += 3) {
    const n = ((input[i] ?? 0) << 16) | ((input[i + 1] ?? 0) << 8) | (input[i + 2] ?? 0);
    out +=
      URL_ALPHABET[(n >>> 18) & 0x3f]! +
      URL_ALPHABET[(n >>> 12) & 0x3f]! +
      URL_ALPHABET[(n >>> 6) & 0x3f]! +
      URL_ALPHABET[n & 0x3f]!;
  }
  const rem = input.length - i;
  if (rem === 1) {
    const a = input[i] ?? 0;
    out += URL_ALPHABET[(a >>> 2) & 0x3f]! + URL_ALPHABET[(a & 0x03) << 4]!;
  } else if (rem === 2) {
    const n = ((input[i] ?? 0) << 8) | (input[i + 1] ?? 0);
    out +=
      URL_ALPHABET[(n >>> 10) & 0x3f]! +
      URL_ALPHABET[(n >>> 4) & 0x3f]! +
      URL_ALPHABET[(n & 0x0f) << 2]!;
  }
  return out;
}

function decodeUrlSextet(code: number): number {
  if (code >= 65 && code <= 90) return code - 65; // A-Z
  if (code >= 97 && code <= 122) return code - 97 + 26; // a-z
  if (code >= 48 && code <= 57) return code - 48 + 52; // 0-9
  if (code === 45) return 62; // -
  if (code === 95) return 63; // _
  return -1;
}

/**
 * Decodes strict canonical RFC 4648 base64url without padding.
 * Rejects `=`, `+`, `/`, whitespace, invalid lengths (`len % 4 === 1`), and non-zero trailing bits.
 */
export function base64UrlDecode(input: string): Uint8Array {
  const rem = input.length % 4;
  if (rem === 1) {
    throw new Error("invalid base64url length");
  }
  const outLen = Math.floor(input.length / 4) * 3 + (rem === 0 ? 0 : rem === 2 ? 1 : 2);
  const out = new Uint8Array(outLen);
  let inIdx = 0;
  let outIdx = 0;
  const fullChunksEnd = input.length - rem;

  while (inIdx < fullChunksEnd) {
    const v0 = decodeUrlSextet(input.charCodeAt(inIdx));
    const v1 = decodeUrlSextet(input.charCodeAt(inIdx + 1));
    const v2 = decodeUrlSextet(input.charCodeAt(inIdx + 2));
    const v3 = decodeUrlSextet(input.charCodeAt(inIdx + 3));
    if ((v0 | v1 | v2 | v3) < 0) {
      throw new Error("invalid base64url character");
    }
    const n = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
    out[outIdx++] = (n >>> 16) & 0xff;
    out[outIdx++] = (n >>> 8) & 0xff;
    out[outIdx++] = n & 0xff;
    inIdx += 4;
  }

  if (rem === 2) {
    const v0 = decodeUrlSextet(input.charCodeAt(inIdx));
    const v1 = decodeUrlSextet(input.charCodeAt(inIdx + 1));
    if ((v0 | v1) < 0 || (v1 & 0x0f) !== 0) {
      throw new Error("invalid or non-canonical base64url tail");
    }
    out[outIdx] = (v0 << 2) | (v1 >>> 4);
  } else if (rem === 3) {
    const v0 = decodeUrlSextet(input.charCodeAt(inIdx));
    const v1 = decodeUrlSextet(input.charCodeAt(inIdx + 1));
    const v2 = decodeUrlSextet(input.charCodeAt(inIdx + 2));
    if ((v0 | v1 | v2) < 0 || (v2 & 0x03) !== 0) {
      throw new Error("invalid or non-canonical base64url tail");
    }
    out[outIdx++] = (v0 << 2) | (v1 >>> 4);
    out[outIdx] = ((v1 << 4) | (v2 >>> 2)) & 0xff;
  }

  return out;
}

export function base64StdEncode(input: Uint8Array): string {
  if (input.length === 0) return "";
  let out = "";
  let i = 0;
  for (; i + 2 < input.length; i += 3) {
    const n = ((input[i] ?? 0) << 16) | ((input[i + 1] ?? 0) << 8) | (input[i + 2] ?? 0);
    out +=
      STD_ALPHABET[(n >>> 18) & 0x3f]! +
      STD_ALPHABET[(n >>> 12) & 0x3f]! +
      STD_ALPHABET[(n >>> 6) & 0x3f]! +
      STD_ALPHABET[n & 0x3f]!;
  }
  const rem = input.length - i;
  if (rem === 1) {
    const a = input[i] ?? 0;
    out += STD_ALPHABET[(a >>> 2) & 0x3f]! + STD_ALPHABET[(a & 0x03) << 4]! + "==";
  } else if (rem === 2) {
    const n = ((input[i] ?? 0) << 8) | (input[i + 1] ?? 0);
    out +=
      STD_ALPHABET[(n >>> 10) & 0x3f]! +
      STD_ALPHABET[(n >>> 4) & 0x3f]! +
      STD_ALPHABET[(n & 0x0f) << 2]! +
      "=";
  }
  return out;
}

function decodeStdSextet(code: number): number {
  if (code >= 65 && code <= 90) return code - 65;
  if (code >= 97 && code <= 122) return code - 97 + 26;
  if (code >= 48 && code <= 57) return code - 48 + 52;
  if (code === 43) return 62; // +
  if (code === 47) return 63; // /
  return -1;
}

export function base64StdDecode(input: string): Uint8Array {
  const clean = input.replace(/\s+/g, "");
  if (clean.length === 0 || clean.length % 4 !== 0) {
    throw new Error("invalid standard base64 length");
  }
  const padding = clean.endsWith("==") ? 2 : clean.endsWith("=") ? 1 : 0;
  const outLen = (clean.length / 4) * 3 - padding;
  const out = new Uint8Array(outLen);
  let outIdx = 0;

  for (let i = 0; i < clean.length; i += 4) {
    const isLast = i + 4 === clean.length;
    const c0 = clean.charCodeAt(i);
    const c1 = clean.charCodeAt(i + 1);
    const c2 = clean.charCodeAt(i + 2);
    const c3 = clean.charCodeAt(i + 3);
    const v0 = decodeStdSextet(c0);
    const v1 = decodeStdSextet(c1);
    if ((v0 | v1) < 0) {
      throw new Error("invalid standard base64 character");
    }
    if (c2 === 61) {
      if (!isLast || c3 !== 61 || (v1 & 0x0f) !== 0) {
        throw new Error("invalid standard base64 padding");
      }
      out[outIdx++] = (v0 << 2) | (v1 >>> 4);
    } else if (c3 === 61) {
      if (!isLast) {
        throw new Error("invalid standard base64 padding");
      }
      const v2 = decodeStdSextet(c2);
      if (v2 < 0 || (v2 & 0x03) !== 0) {
        throw new Error("invalid standard base64 character");
      }
      out[outIdx++] = (v0 << 2) | (v1 >>> 4);
      out[outIdx++] = ((v1 << 4) | (v2 >>> 2)) & 0xff;
    } else {
      const v2 = decodeStdSextet(c2);
      const v3 = decodeStdSextet(c3);
      if ((v2 | v3) < 0) {
        throw new Error("invalid standard base64 character");
      }
      out[outIdx++] = (v0 << 2) | (v1 >>> 4);
      out[outIdx++] = ((v1 << 4) | (v2 >>> 2)) & 0xff;
      out[outIdx++] = ((v2 << 6) | v3) & 0xff;
    }
  }
  return out;
}
