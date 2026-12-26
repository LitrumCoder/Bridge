import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const SKIP_FILES = new Set(['update.json', 'SHA256SUMS']);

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

export function buildUpdateArtifacts({ tag, repo, dir, notesFile, outManifest, outSums }) {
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

  const sums = assets.map((a) => `${a.sha256}  ${a.name}`).join('\n') + (assets.length ? '\n' : '');
  writeFileSync(outManifest, `${JSON.stringify(manifest, null, 2)}\n`, 'utf8');
  writeFileSync(outSums, sums, 'utf8');
  return { manifest, sums };
}

function runSelfTest() {
  const dir = mkdtempSync(join(tmpdir(), 'bridge-manifest-'));
  const notesDir = mkdtempSync(join(tmpdir(), 'bridge-manifest-notes-'));
  try {
    writeFileSync(join(dir, 'Bridge_0.1.0_x64-setup.exe'), 'hello-windows');
    writeFileSync(join(dir, 'bridge-v0.1.0-android.apk'), 'hello-android');
    writeFileSync(join(dir, 'update.json'), '{}');
    writeFileSync(join(dir, 'SHA256SUMS'), 'old');
    const notesPath = join(notesDir, 'notes.md');
    writeFileSync(notesPath, 'Release notes\n');
    const outManifest = join(dir, 'out-update.json');
    const outSums = join(dir, 'out-SHA256SUMS');

    const { manifest, sums } = buildUpdateArtifacts({
      tag: 'v0.1.0',
      repo: 'LitrumCoder/Bridge',
      dir,
      notesFile: notesPath,
      outManifest,
      outSums,
    });
    assert.equal(manifest.version, '0.1.0');
    assert.equal(manifest.assets.length, 2);
    assert.equal(manifest.assets[0].name, 'Bridge_0.1.0_x64-setup.exe');
    assert.equal(manifest.assets[1].name, 'bridge-v0.1.0-android.apk');
    assert.match(manifest.assets[0].sha256, /^[0-9a-f]{64}$/);
    assert.match(sums, new RegExp(`^${manifest.assets[0].sha256}  Bridge_0\\.1\\.0_x64-setup\\.exe`, 'm'));
    assert.equal(JSON.parse(readFileSync(outManifest, 'utf8')).version, '0.1.0');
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
  const { manifest } = buildUpdateArtifacts({
    tag: opts.tag,
    repo: opts.repo ?? 'LitrumCoder/Bridge',
    dir: opts.dir,
    notesFile: opts['notes-file'],
    outManifest: opts['out-manifest'],
    outSums: opts['out-sums'],
  });
  console.log(`Generated update manifest for ${manifest.tag} with ${manifest.assets.length} assets.`);
}
