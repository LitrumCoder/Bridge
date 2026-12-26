import assert from 'node:assert/strict';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const SEMVER_RE = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$/;

export function parseTagVersion(raw) {
  const version = String(raw ?? '').trim().replace(/^v/, '');
  const match = SEMVER_RE.exec(version);
  if (!match) {
    throw new Error(`Invalid semver version/tag: "${raw}"`);
  }
  const major = Number(match[1]);
  const minor = Number(match[2]);
  const patch = Number(match[3]);
  if (minor >= 100 || patch >= 100) {
    throw new Error(`Minor/patch must be < 100 for monotonic Android versionCode: "${version}"`);
  }
  const versionCode = major * 10000 + minor * 100 + patch;
  if (versionCode <= 0) {
    throw new Error(`Android versionCode must be positive: "${version}"`);
  }
  return { version, versionCode, prerelease: match[4] ?? null };
}

function replaceOnce(content, pattern, replacement, label) {
  let count = 0;
  const next = content.replace(pattern, (...args) => {
    count++;
    if (typeof replacement === 'function') {
      return replacement(...args);
    }
    return replacement.replace(/\$(\d+)/g, (_, idx) => args[Number(idx)] ?? '');
  });
  if (count !== 1) {
    throw new Error(`Expected exactly 1 match for ${label}, found ${count}`);
  }
  return next;
}

export function syncVersionFiles(rootDir, rawVersion, { checkOnly = false } = {}) {
  const { version, versionCode } = parseTagVersion(rawVersion);
  const edits = [
    {
      path: join(rootDir, 'Cargo.toml'),
      transform: (text) =>
        replaceOnce(
          text,
          /(\[workspace\.package\][\s\S]*?^version\s*=\s*")([^"]+)(")/m,
          (_, p1, _p2, p3) => `${p1}${version}${p3}`,
          'Cargo.toml [workspace.package].version',
        ),
    },
    {
      path: join(rootDir, 'apps', 'desktop', 'src-tauri', 'Cargo.toml'),
      transform: (text) =>
        replaceOnce(
          text,
          /(\[package\][\s\S]*?^version\s*=\s*")([^"]+)(")/m,
          (_, p1, _p2, p3) => `${p1}${version}${p3}`,
          'apps/desktop/src-tauri/Cargo.toml [package].version',
        ),
    },
    {
      path: join(rootDir, 'apps', 'desktop', 'src-tauri', 'tauri.conf.json'),
      transform: (text) => {
        const obj = JSON.parse(text);
        obj.version = version;
        return `${JSON.stringify(obj, null, 2)}\n`;
      },
    },
    {
      path: join(rootDir, 'apps', 'desktop', 'package.json'),
      transform: (text) => {
        const obj = JSON.parse(text);
        obj.version = version;
        return `${JSON.stringify(obj, null, 2)}\n`;
      },
    },
    {
      path: join(rootDir, 'apps', 'android', 'app', 'build.gradle.kts'),
      transform: (text) => {
        const withCode = replaceOnce(
          text,
          /(\bversionCode\s*=\s*)(\d+)/,
          (_, p1) => `${p1}${versionCode}`,
          'build.gradle.kts versionCode',
        );
        return replaceOnce(
          withCode,
          /(\bversionName\s*=\s*")([^"]+)(")/,
          (_, p1, _p2, p3) => `${p1}${version}${p3}`,
          'build.gradle.kts versionName',
        );
      },
    },
  ];

  const changed = [];
  for (const edit of edits) {
    const before = readFileSync(edit.path, 'utf8');
    const after = edit.transform(before);
    if (before !== after) {
      changed.push(edit.path);
      if (!checkOnly) {
        writeFileSync(edit.path, after, 'utf8');
      }
    }
  }
  return { version, versionCode, changed };
}

function runSelfTest() {
  const parsed = parseTagVersion('v1.2.3-beta.1');
  assert.equal(parsed.version, '1.2.3-beta.1');
  assert.equal(parsed.versionCode, 10203);
  assert.equal(parsed.prerelease, 'beta.1');
  assert.throws(() => parseTagVersion('bad-tag'));
  assert.throws(() => parseTagVersion('v0.0.0'));
  assert.throws(() => parseTagVersion('v1.100.0'));

  const dir = mkdtempSync(join(tmpdir(), 'bridge-sync-ver-'));
  try {
    mkdirSync(join(dir, 'apps', 'desktop', 'src-tauri'), { recursive: true });
    mkdirSync(join(dir, 'apps', 'android', 'app'), { recursive: true });
    writeFileSync(join(dir, 'Cargo.toml'), '[workspace.package]\nversion = "0.1.0"\nedition = "2024"\n');
    writeFileSync(join(dir, 'apps', 'desktop', 'src-tauri', 'Cargo.toml'), '[package]\nname = "bridge-app"\nversion = "0.1.0"\n');
    writeFileSync(join(dir, 'apps', 'desktop', 'src-tauri', 'tauri.conf.json'), '{\n  "version": "0.1.0"\n}\n');
    writeFileSync(join(dir, 'apps', 'desktop', 'package.json'), '{\n  "name": "bridge-app",\n  "version": "0.1.0"\n}\n');
    writeFileSync(
      join(dir, 'apps', 'android', 'app', 'build.gradle.kts'),
      'defaultConfig {\n    versionCode = 1\n    versionName = "0.1.0"\n}\n',
    );

    const res = syncVersionFiles(dir, 'v0.2.5');
    assert.equal(res.version, '0.2.5');
    assert.equal(res.versionCode, 205);
    assert.equal(res.changed.length, 5);
    assert.match(readFileSync(join(dir, 'Cargo.toml'), 'utf8'), /version = "0\.2\.5"/);
    assert.match(readFileSync(join(dir, 'apps', 'android', 'app', 'build.gradle.kts'), 'utf8'), /versionCode = 205/);
    assert.match(readFileSync(join(dir, 'apps', 'android', 'app', 'build.gradle.kts'), 'utf8'), /versionName = "0\.2\.5"/);
    assert.equal(syncVersionFiles(dir, 'v0.2.5', { checkOnly: true }).changed.length, 0);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
  console.log('sync-version self-test passed.');
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const args = process.argv.slice(2);
  if (args.includes('--self-test')) {
    runSelfTest();
    process.exit(0);
  }
  const checkOnly = args.includes('--check');
  const tagArg = args.find((a) => !a.startsWith('--'));
  if (!tagArg) {
    console.error('Usage: node .github/scripts/sync-version.mjs [--check] <vX.Y.Z>');
    process.exit(1);
  }
  const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..');
  const result = syncVersionFiles(repoRoot, tagArg, { checkOnly });
  if (checkOnly && result.changed.length > 0) {
    console.error(`Version mismatch for ${result.version}: ${result.changed.join(', ')}`);
    process.exit(1);
  }
  console.log(
    `Version ${checkOnly ? 'verified' : 'synced'}: ${result.version} (Android versionCode=${result.versionCode}, updated=${result.changed.length})`,
  );
}
