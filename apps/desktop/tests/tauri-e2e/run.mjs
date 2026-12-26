import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const repoRoot = path.resolve(import.meta.dirname, '../../../..');
const ext = process.platform === 'win32' ? '.exe' : '';
const daemonBin =
  process.env.BRIDGE_DAEMON_BIN ?? path.join(repoRoot, 'target', 'debug', `bridged${ext}`);
const appBin =
  process.env.BRIDGE_APP_BIN ??
  path.join(repoRoot, 'apps', 'desktop', 'src-tauri', 'target', 'debug', `bridge-app${ext}`);
const driverPort = Number(process.env.TAURI_DRIVER_PORT ?? 4444);
const baseUrl = `http://127.0.0.1:${driverPort}`;

const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'bridge-tauri-e2e-'));
const dataDir = path.join(tmpDir, 'data');
const ipcEndpoint =
  process.platform === 'win32'
    ? `bridge-e2e-${process.pid}`
    : path.join(tmpDir, 'ipc.sock');

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function waitForDriver() {
  for (let i = 0; i < 60; i++) {
    try {
      const r = await fetch(`${baseUrl}/status`);
      if (r.ok) return;
    } catch {
      // keep polling
    }
    await sleep(250);
  }
  throw new Error('tauri-driver did not become ready');
}

async function wd(method, p, body) {
  const r = await fetch(`${baseUrl}${p}`, {
    method,
    headers: body ? { 'content-type': 'application/json' } : undefined,
    body: body ? JSON.stringify(body) : undefined,
  });
  const json = await r.json();
  if (!r.ok) {
    throw new Error(`WebDriver ${method} ${p} failed (${r.status}): ${JSON.stringify(json)}`);
  }
  return json.value;
}

const daemon = spawn(
  daemonBin,
  [
    '--no-input',
    '--no-midi',
    '--no-clipboard',
    '--no-mdns',
    '--listen',
    '127.0.0.1:0',
    '--data-dir',
    dataDir,
    '--ipc',
    ipcEndpoint,
    '--name',
    'e2e-node',
  ],
  { stdio: 'inherit' },
);

let driver;
let sessionId;

try {
  if (process.platform !== 'win32') {
    for (let i = 0; i < 40 && !fs.existsSync(ipcEndpoint); i++) {
      await sleep(100);
    }
    assert.ok(fs.existsSync(ipcEndpoint), 'bridged IPC socket created');
  } else {
    await sleep(600);
  }

  driver = spawn('tauri-driver', ['--port', String(driverPort)], {
    stdio: 'inherit',
    env: {
      ...process.env,
      BRIDGE_IPC: ipcEndpoint,
      BRIDGE_NO_SPAWN: '1',
      WEBKIT_DISABLE_DMABUF_RENDERER: process.env.WEBKIT_DISABLE_DMABUF_RENDERER ?? '1',
      WEBKIT_DISABLE_COMPOSITING_MODE: process.env.WEBKIT_DISABLE_COMPOSITING_MODE ?? '1',
    },
  });
  await waitForDriver();

  const session = await wd('POST', '/session', {
    capabilities: {
      alwaysMatch: {
        'tauri:options': {
          application: appBin,
        },
      },
    },
  });
  sessionId = session.sessionId ?? session.value?.sessionId;
  assert.ok(sessionId, 'WebDriver session id returned');

  // Wait for Svelte app + Settings tab to render and fetch daemon status over real IPC.
  let settingsBtn;
  for (let i = 0; i < 80; i++) {
    try {
      settingsBtn = await wd('POST', `/session/${sessionId}/element`, {
        using: 'css selector',
        value: '[data-section="settings"]',
      });
      if (settingsBtn) break;
    } catch {
      await sleep(250);
    }
  }
  if (!settingsBtn) {
    const diag = await wd('POST', `/session/${sessionId}/execute/sync`, {
      script:
        'return JSON.stringify({ href: location.href, readyState: document.readyState, title: document.title, html: (document.body?.innerHTML ?? "").slice(0, 1000) });',
      args: [],
    }).catch((err) => `diag failed: ${err}`);
    assert.ok(settingsBtn, `Settings navigation button found (dom: ${diag})`);
  }
  const elemId = settingsBtn['element-6066-11e4-a52e-4f735466cecf'] ?? settingsBtn.ELEMENT;
  await wd('POST', `/session/${sessionId}/element/${elemId}/click`, {});

  let bodyText = '';
  for (let i = 0; i < 40; i++) {
    bodyText = await wd('POST', `/session/${sessionId}/execute/sync`, {
      script: 'return document.body.innerText;',
      args: [],
    });
    if (bodyText.includes('e2e-node')) break;
    await sleep(250);
  }
  assert.ok(bodyText.includes('e2e-node'), `expected e2e-node in UI, got: ${bodyText}`);
  console.log('tauri-driver e2e passed: real IPC round-trip verified');
} finally {
  if (sessionId) {
    await fetch(`${baseUrl}/session/${sessionId}`, { method: 'DELETE' }).catch(() => {});
  }
  driver?.kill();
  daemon.kill();
  fs.rmSync(tmpDir, { recursive: true, force: true });
}
