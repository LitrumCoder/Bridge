import assert from 'node:assert/strict';
import {
  createHash,
  createPrivateKey,
  createPublicKey,
  generateKeyPairSync,
  sign as cryptoSign,
  verify as cryptoVerify,
} from 'node:crypto';
import { mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const SKIP_FILES = new Set(['update.json', 'update.json.sig', 'SHA256SUMS']);
// ASN.1 DER prefix for Ed25519 PKCS#8 private key wrapping a 32-byte raw seed.
const ED25519_PKCS8_PREFIX = Buffer.from('302e020100300506032b657004220420', 'hex');

function sha256Hex(filePath) {
  const hash = createHash('sha256');
  hash.update(readFileSync(filePath));
  return hash.digest('hex');
}

function parseArgs(argv) {
  const opts = {};
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--self-test') {
      opts.selfTest = true;
      continue;
    }
    if (arg.startsWith('--') && i + 1 < argv.length) {
      opts[arg.slice(2)] = argv[++i];
    }
  }
  return opts;
}

/**
 * Loads an Ed25519 signing key from:
 * - PKCS#8 PEM string ("-----BEGIN PRIVATE KEY-----..."),
 * - 64-char hex raw 32-byte Ed25519 seed, or
 * - base64-encoded PKCS#8 DER / 32-byte raw seed.
 */
export function parseEd25519PrivateKey(rawKey) {
  const trimmed = rawKey.trim();
  if (!trimmed) {
    throw new Error('Empty Ed25519 signing key');
  }
  if (trimmed.includes('-----BEGIN')) {
    const key = createPrivateKey(trimmed);
    if (key.asymmetricKeyType !== 'ed25519') {
      throw new Error(`Expected ed25519 private key, got ${key.asymmetricKeyType}`);
    }
    return key;
  }
  if (/^[0-9a-fA-F]{64}$/.test(trimmed)) {
    const seed = Buffer.from(trimmed, 'hex');
    return createPrivateKey({
      key: Buffer.concat([ED25519_PKCS8_PREFIX, seed]),
      format: 'der',
      type: 'pkcs8',
    });
  }
  const decoded = Buffer.from(trimmed, 'base64');
  if (decoded.length === 32) {
    return createPrivateKey({
      key: Buffer.concat([ED25519_PKCS8_PREFIX, decoded]),
      format: 'der',
      type: 'pkcs8',
    });
  }
  const key = createPrivateKey({
    key: decoded,
    format: 'der',
    type: 'pkcs8',
  });
  if (key.asymmetricKeyType !== 'ed25519') {
    throw new Error(`Expected ed25519 private key, got ${key.asymmetricKeyType}`);
  }
  return key;
}

export function signManifestBytes(manifestBytes, rawSigningKey) {
  const privateKey = parseEd25519PrivateKey(rawSigningKey);
  const sig = cryptoSign(null, manifestBytes, privateKey);
  return sig.toString('hex');
}

export function buildUpdateArtifacts({
  tag,
  repo,
  dir,
  notesFile,
  outManifest,
  outSums,
  outSig,
  signingKey,
}) {
  if (!tag || !repo || !dir || !outManifest || !outSums) {
    throw new Error('Missing required arguments: --tag, --repo, --dir, --out-manifest, --out-sums');
  }
  const version = tag.trim().replace(/^v/, '');
  if (!/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(version)) {
    throw new Error(`Invalid release tag: "${tag}"`);
  }
  const notes = notesFile ? readFileSync(notesFile, 'utf8').trim() : '';
  const names = readdirSync(dir)
    .filter((name) => !SKIP_FILES.has(name) && statSync(join(dir, name)).isFile())
    .sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));

  const assets = names.map((name) => {
    const full = join(dir, name);
    const size = statSync(full).size;
    const sha256 = sha256Hex(full);
    const encoded = encodeURIComponent(name);
    return {
      name,
      url: `https://github.com/${repo}/releases/download/${encodeURIComponent(tag)}/${encoded}`,
      size,
      sha256,
    };
  });

  const manifest = {
    version,
    tag,
    html_url: `https://github.com/${repo}/releases/tag/${encodeURIComponent(tag)}`,
    notes,
    assets,
  };

  const manifestText = `${JSON.stringify(manifest, null, 2)}\n`;
  const sums = assets.map((a) => `${a.sha256}  ${a.name}`).join('\n') + (assets.length ? '\n' : '');
  writeFileSync(outManifest, manifestText, 'utf8');
  writeFileSync(outSums, sums, 'utf8');

  let signature = null;
  const effectiveKey = signingKey ?? process.env.UPDATE_SIGNING_KEY ?? '';
  if (effectiveKey.trim()) {
    signature = signManifestBytes(Buffer.from(manifestText, 'utf8'), effectiveKey);
    const sigTarget = outSig || `${outManifest}.sig`;
    writeFileSync(sigTarget, `${signature}\n`, 'utf8');
  } else if (outSig) {
    throw new Error('--out-sig requested but UPDATE_SIGNING_KEY / --signing-key is not set');
  }

  return { manifest, sums, signature };
}

function runSelfTest() {
  const dir = mkdtempSync(join(tmpdir(), 'bridge-manifest-'));
  const notesDir = mkdtempSync(join(tmpdir(), 'bridge-manifest-notes-'));
  try {
    writeFileSync(join(dir, 'Bridge_0.1.0_x64-setup.exe'), 'hello-windows');
    writeFileSync(join(dir, 'bridge-v0.1.0-android.apk'), 'hello-android');
    writeFileSync(join(dir, 'update.json'), '{}');
    writeFileSync(join(dir, 'update.json.sig'), 'oldsig');
    writeFileSync(join(dir, 'SHA256SUMS'), 'old');
    const notesPath = join(notesDir, 'notes.md');
    writeFileSync(notesPath, 'Release notes\n');
    const outManifest = join(dir, 'out-update.json');
    const outSums = join(dir, 'out-SHA256SUMS');
    const outSig = join(dir, 'out-update.json.sig');

    // 1. Unsigned manifest build (default when UPDATE_SIGNING_KEY is unset).
    const { manifest, sums, signature: noSig } = buildUpdateArtifacts({
      tag: 'v0.1.0',
      repo: 'LitrumCoder/Bridge',
      dir,
      notesFile: notesPath,
      outManifest,
      outSums,
      signingKey: '',
    });
    assert.equal(manifest.version, '0.1.0');
    assert.equal(manifest.assets.length, 2);
    assert.equal(manifest.assets[0].name, 'Bridge_0.1.0_x64-setup.exe');
    assert.equal(manifest.assets[1].name, 'bridge-v0.1.0-android.apk');
    assert.match(manifest.assets[0].sha256, /^[0-9a-f]{64}$/);
    assert.match(sums, new RegExp(`^${manifest.assets[0].sha256}  Bridge_0\\.1\\.0_x64-setup\\.exe`, 'm'));
    assert.equal(JSON.parse(readFileSync(outManifest, 'utf8')).version, '0.1.0');
    assert.equal(noSig, null);

    // 2. Signed manifest with Ed25519 PKCS#8 PEM key.
    const { privateKey, publicKey } = generateKeyPairSync('ed25519');
    const pem = privateKey.export({ format: 'pem', type: 'pkcs8' }).toString();
    const { signature } = buildUpdateArtifacts({
      tag: 'v0.2.0',
      repo: 'LitrumCoder/Bridge',
      dir,
      notesFile: notesPath,
      outManifest,
      outSums,
      outSig,
      signingKey: pem,
    });
    assert.match(signature, /^[0-9a-f]{128}$/);
    const manifestBytes = readFileSync(outManifest);
    const sigHex = readFileSync(outSig, 'utf8').trim();
    assert.equal(sigHex, signature);
    assert.equal(cryptoVerify(null, manifestBytes, publicKey, Buffer.from(sigHex, 'hex')), true);
    assert.equal(
      cryptoVerify(null, Buffer.from('tampered'), publicKey, Buffer.from(sigHex, 'hex')),
      false,
    );

    // 3. Raw 32-byte hex seed signing key also works and produces matching verification.
    const pkcs8Der = privateKey.export({ format: 'der', type: 'pkcs8' });
    const rawSeedHex = pkcs8Der.subarray(pkcs8Der.length - 32).toString('hex');
    const sigFromSeed = signManifestBytes(manifestBytes, rawSeedHex);
    const pubFromSeed = createPublicKey(parseEd25519PrivateKey(rawSeedHex));
    assert.equal(cryptoVerify(null, manifestBytes, pubFromSeed, Buffer.from(sigFromSeed, 'hex')), true);
  } finally {
    rmSync(dir, { recursive: true, force: true });
    rmSync(notesDir, { recursive: true, force: true });
  }
  console.log('make-update-manifest self-test passed.');
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.selfTest) {
    runSelfTest();
    process.exit(0);
  }
  const { manifest, signature } = buildUpdateArtifacts({
    tag: opts.tag,
    repo: opts.repo ?? 'LitrumCoder/Bridge',
    dir: opts.dir,
    notesFile: opts['notes-file'],
    outManifest: opts['out-manifest'],
    outSums: opts['out-sums'],
    outSig: opts['out-sig'],
    signingKey: opts['signing-key'],
  });
  console.log(
    `Generated update manifest for ${manifest.tag} with ${manifest.assets.length} assets${signature ? ' (signed)' : ''}.`,
  );
}
