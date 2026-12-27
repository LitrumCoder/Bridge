import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import App from '../../src/App.svelte';
import { base32 } from '../../src/lib/base32';
import { daemon } from '../../src/lib/daemon.svelte';
import {
  LAPTOP,
  RENDER_BOX,
  TABLET_REQ,
  type MockState,
  applyWindowsRepairMock,
  handle,
  initialState,
} from '../../src/lib/mock';
import { settings } from '../../src/lib/settings.svelte';
import type { Request, UpdateChannel } from '../../src/lib/types';
import { updater } from '../../src/lib/updater.svelte';

let requests: Request[] = [];
let state: MockState;
let startDaemonCalls = 0;
let installUpdateCalls = 0;
let lastInstallSilent: boolean | undefined;
let checkUpdateCalls = 0;

beforeEach(() => {
  state = initialState();
  requests = [];
  startDaemonCalls = 0;
  installUpdateCalls = 0;
  lastInstallSilent = undefined;
  checkUpdateCalls = 0;
  daemon.reset();
  updater.status = { kind: 'idle' };
  updater.autoUpdate = true;
  updater.channel = 'stable';
  updater.skippedVersion = null;
  updater.silentInstall = true;
  updater.dismissedVersion = null;
  settings.setLang('en');
  settings.setTheme('light');
  settings.setWizardDismissed(false);

  mockIPC((cmd, args) => {
    if (cmd === 'ipc') {
      const r = (args as { request: Request }).request;
      requests.push(r);
      return handle(state, r);
    }
    if (cmd === 'qr_svg') return '<svg data-testid="qr"></svg>';
    if (cmd === 'start_daemon') {
      startDaemonCalls++;
      return null;
    }
    if (cmd === 'get_ui_autostart') return state.uiAutostart;
    if (cmd === 'set_ui_autostart') {
      state.uiAutostart = (args as { enabled: boolean }).enabled;
      return null;
    }
    if (cmd === 'app_version') return '0.2.0';
    if (cmd === 'get_update_status') return state.updateState;
    if (cmd === 'check_for_updates') {
      checkUpdateCalls++;
      state.updateState = { kind: 'upToDate', current: '0.2.0' };
      return state.updateState;
    }
    if (cmd === 'install_update') {
      installUpdateCalls++;
      lastInstallSilent = (args as { silent?: boolean } | undefined)?.silent;
      return null;
    }
    if (cmd === 'get_auto_update') return state.autoUpdate;
    if (cmd === 'set_auto_update') {
      state.autoUpdate = (args as { enabled: boolean }).enabled;
      return null;
    }
    if (cmd === 'get_update_channel') return state.updateChannel;
    if (cmd === 'set_update_channel') {
      state.updateChannel = (args as { channel: UpdateChannel }).channel;
      return null;
    }
    if (cmd === 'get_skipped_version') return state.skippedVersion;
    if (cmd === 'skip_update_version') {
      state.skippedVersion = (args as { version: string | null }).version;
      return null;
    }
    if (cmd === 'diagnose_network') return state.diagnosis;
    if (cmd === 'repair_windows_network') return applyWindowsRepairMock(state);
    if (cmd === 'pending_pairing_requests') return state.pendingPairings;
    if (cmd === 'accept_pairing') {
      const device = (args as { device: string }).device;
      requests.push({ AcceptPairing: { device } });
      handle(state, { AcceptPairing: { device } });
      return null;
    }
    if (cmd === 'decline_pairing') {
      const device = (args as { device: string }).device;
      requests.push({ DeclinePairing: { device } });
      handle(state, { DeclinePairing: { device } });
      return null;
    }
    return null;
  });
});

afterEach(() => {
  daemon.stop();
  updater.stop();
  cleanup();
  clearMocks();
});

describe('App', () => {
  it('lists paired devices, cloud map, outdated peer badge, and cursor location', async () => {
    render(App);
    expect(await screen.findByText('laptop')).toBeTruthy();
    expect(screen.getByText('phone')).toBeTruthy();
    expect(screen.getByText('render-box')).toBeTruthy();
    expect(screen.getByTestId('cloud-map')).toBeTruthy();
    expect(screen.getByTestId('outdated-peers-banner')).toBeTruthy();
    expect(screen.getByTestId('cursor-here-badge').textContent?.trim()).toBe('Cursor here');
    await waitFor(() => expect(screen.getByTestId('cursor').textContent).toContain('laptop'));
  });

  it('sends SetPermissions with all 5 permissions including MIDI and Control', async () => {
    render(App);
    await screen.findByText('laptop');
    const midiBoxes = screen.getAllByLabelText('MIDI');
    await fireEvent.click(midiBoxes[0]!);
    await waitFor(() =>
      expect(requests).toContainEqual({ SetPermissions: { device: base32(LAPTOP), granted: [1, 2, 3, 5, 4] } }),
    );
  });

  it('shows incoming pairing SAS card and accepts pairing request', async () => {
    render(App);
    const sas = await screen.findByTestId('incoming-sas');
    expect(sas.textContent).toBe('K7M2-9P4Q');
    await fireEvent.click(screen.getByTestId('accept-pair'));
    await waitFor(() =>
      expect(requests).toContainEqual({ AcceptPairing: { device: base32(TABLET_REQ) } }),
    );
  });

  it('supports Fleet Control actions, dangerous confirmation, URL validation, and Wake-on-LAN', async () => {
    render(App);
    await screen.findByText('laptop');

    // Ping device
    const pingButtons = screen.getAllByTestId('ping-btn');
    await fireEvent.click(pingButtons[0]!);
    await waitFor(() =>
      expect(requests).toContainEqual({ SendControl: { device: base32(LAPTOP), command: 'PingDevice' } }),
    );

    // Dangerous action requires explicit confirmation
    const lockButtons = screen.getAllByTestId('lock-btn');
    await fireEvent.click(lockButtons[0]!);
    expect(await screen.findByTestId('danger-confirm')).toBeTruthy();
    await fireEvent.click(screen.getByTestId('confirm-danger-btn'));
    await waitFor(() =>
      expect(requests).toContainEqual({ SendControl: { device: base32(LAPTOP), command: 'LockScreen' } }),
    );

    // Open URL with validation
    const urlToggles = screen.getAllByTestId('open-url-toggle');
    await fireEvent.click(urlToggles[0]!);
    const urlInput = screen.getByPlaceholderText('https://example.com');
    await fireEvent.input(urlInput, { target: { value: 'https://example.org/docs' } });
    await fireEvent.submit(screen.getByTestId('open-url-form'));
    await waitFor(() =>
      expect(requests).toContainEqual({
        SendControl: { device: base32(LAPTOP), command: { OpenUrl: 'https://example.org/docs' } },
      }),
    );

    // Wake-on-LAN for offline PC with MAC
    await fireEvent.click(screen.getByTestId('wol-btn'));
    await waitFor(() => expect(requests).toContainEqual({ WakePeer: { device: base32(RENDER_BOX) } }));
  });

  it('opens comic speech-bubble hint and closes on Escape', async () => {
    render(App);
    await screen.findByText('laptop');
    const hintBtn = screen.getAllByTestId('hint-btn-fingerprint')[0]!;
    await fireEvent.click(hintBtn);
    expect(await screen.findByTestId('hint-bubble-fingerprint')).toBeTruthy();
    await fireEvent.keyDown(document, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByTestId('hint-bubble-fingerprint')).toBeNull());
  });

  it('hides and reopens the 3-step onboarding wizard', async () => {
    render(App);
    expect(await screen.findByTestId('onboarding-wizard')).toBeTruthy();
    await fireEvent.click(screen.getByTestId('hide-wizard'));
    await waitFor(() => expect(screen.queryByTestId('onboarding-wizard')).toBeNull());
    await fireEvent.click(screen.getByTestId('reopen-wizard'));
    expect(await screen.findByTestId('onboarding-wizard')).toBeTruthy();
  });

  it('shows a pairing code, QR, and supports pairing via bridge:// URI', async () => {
    render(App);
    await fireEvent.click(await screen.findByTestId('show-code'));
    expect((await screen.findByTestId('pair-code')).textContent).toBe('483 921');
    expect(screen.getByTestId('qr')).toBeTruthy();
    await fireEvent.click(screen.getByTestId('close-code'));
    await waitFor(() => expect(requests).toContain('ClosePairing'));

    const targetInput = screen.getByLabelText(settings.t.devices.pairTarget);
    await fireEvent.input(targetInput, { target: { value: 'bridge://pair?d=abc&c=123' } });
    const pairButtons = screen.getAllByText(settings.t.devices.pairWith, { selector: 'button.primary' });
    await fireEvent.click(pairButtons[pairButtons.length - 1]!);
    await waitFor(() =>
      expect(requests).toContainEqual({ Pair: { target: { Uri: 'bridge://pair?d=abc&c=123' }, code: '' } }),
    );
  });

  it('pauses, runs Network Doctor, and triggers Windows auto-repair', async () => {
    render(App);
    await fireEvent.click(document.querySelector('[data-section="network"]')!);
    await fireEvent.click(await screen.findByText('Pause'));
    await waitFor(() => expect(screen.getByTestId('state').textContent).toBe(settings.t.common.paused));
    await fireEvent.click(screen.getByText('Resume'));
    await waitFor(() => expect(requests).toContain('Resume'));

    // Network Doctor shows repair button and fixes Public profile
    const repairBtn = await screen.findByTestId('repair-windows');
    await fireEvent.click(repairBtn);
    expect(await screen.findByTestId('repair-result')).toBeTruthy();
    await waitFor(() => expect(screen.queryByTestId('repair-windows')).toBeNull());
  });

  it('replays and clears shared clipboard history in Files', async () => {
    render(App);
    await fireEvent.click(document.querySelector('[data-section="files"]')!);
    const entries = await screen.findAllByTestId('clipboard-entry');
    expect(entries.length).toBe(3);

    await fireEvent.click(screen.getAllByTestId('replay-clipboard')[0]!);
    await waitFor(() => expect(requests).toContainEqual({ ReplayClipboardHistory: { id: 3 } }));

    await fireEvent.click(screen.getByTestId('clear-clipboard'));
    await waitFor(() => expect(requests).toContain('ClearClipboardHistory'));
  });

  it('shows incoming transfer confirmation banner and accepts or declines', async () => {
    state.transfers = [
      {
        id: 't-in-1',
        device: LAPTOP,
        outgoing: false,
        items: 1,
        bytes: 2048,
        done_bytes: 0,
        state: 'pending',
        names: ['secret.zip'],
      },
    ];
    render(App);
    const banner = await screen.findByTestId('incoming-confirm');
    expect(banner.textContent).toContain('secret.zip');
    await fireEvent.click(screen.getByText('Accept', { selector: '[data-testid="incoming-confirm"] button' }));
    await waitFor(() => expect(requests).toContainEqual({ AcceptTransfer: { id: 't-in-1' } }));
  });

  it('shows shake locator toast and peer pinged toast on live UiEvents', async () => {
    render(App);
    await screen.findByText('laptop');
    daemon.apply({ Shake: { device: LAPTOP } });
    expect((await screen.findByTestId('shake-banner')).textContent).toContain('laptop');

    daemon.apply({ PeerPinged: { device: LAPTOP } });
    expect((await screen.findByTestId('ping-banner')).textContent).toContain('laptop');
  });

  it('filters daemon logs in the Logs section', async () => {
    render(App);
    await fireEvent.click(document.querySelector('[data-section="logs"]')!);
    expect((await screen.findAllByTestId('log-entry')).length).toBe(2);
    const levelSelect = screen.getByLabelText('Level');
    await fireEvent.change(levelSelect, { target: { value: 'WARN' } });
    await waitFor(() => expect(screen.getAllByTestId('log-entry').length).toBe(1));
  });

  it('updates MIDI port sharing and jitter buffer settings', async () => {
    render(App);
    await fireEvent.click(document.querySelector('[data-section="midi"]')!);
    await screen.findByText('Keystation 49');
    const portBox = screen.getByLabelText(/Keystation 49/) as HTMLInputElement;
    await fireEvent.click(portBox);
    await waitFor(() =>
      expect(requests.some((r) => typeof r === 'object' && 'UpdateSettings' in r)).toBe(true),
    );
  });

  it('edits physical screen size in Layout and saves', async () => {
    render(App);
    await fireEvent.click(document.querySelector('[data-section="layout"]')!);
    const rects = await waitFor(() => {
      const els = document.querySelectorAll('svg.editor rect');
      expect(els.length).toBeGreaterThan(0);
      return els;
    });
    await fireEvent.click(rects[0]!);
    expect((screen.getByTestId('save-layout') as HTMLButtonElement).disabled).toBe(true);
    const wInput = await screen.findByLabelText('Width (mm)');
    await fireEvent.input(wInput, { target: { value: '620' } });
    await fireEvent.click(screen.getByText('Apply size'));
    await fireEvent.click(screen.getByTestId('save-layout'));
    await waitFor(() => expect(requests.some((r) => typeof r === 'object' && 'SetLayout' in r)).toBe(true));
  });

  it('updates settings, activates Pro license, and resets to Free', async () => {
    render(App);
    await fireEvent.click(document.querySelector('[data-section="settings"]')!);
    const autostartBox = await screen.findByLabelText(settings.t.settings.autostart);
    await fireEvent.click(autostartBox);
    await waitFor(() =>
      expect(
        requests.some(
          (r) => typeof r === 'object' && 'UpdateSettings' in r && r.UpdateSettings.autostart === true,
        ),
      ).toBe(true),
    );

    // License activation
    expect(screen.getByTestId('license-tier').textContent).toContain('Pro Trial');
    const keyInput = screen.getByTestId('license-key-input');
    await fireEvent.input(keyInput, { target: { value: 'BRIDGE-PRO-ABCD-1234' } });
    await fireEvent.click(screen.getByTestId('activate-license-btn'));
    await waitFor(() => expect(screen.getByTestId('license-tier').textContent).toContain('Pro'));

    await fireEvent.click(screen.getByTestId('clear-license-btn'));
    await waitFor(() => expect(screen.getByTestId('license-tier').textContent).toContain('Free'));
  });

  it('reports a dead daemon and lets the user start the service', async () => {
    clearMocks();
    mockIPC((cmd) => {
      if (cmd === 'start_daemon') {
        startDaemonCalls++;
        return null;
      }
      throw new Error('daemon is not running');
    });
    render(App);
    expect(await screen.findByRole('alert')).toBeTruthy();
    await fireEvent.click(screen.getByText(settings.t.common.startService));
    await waitFor(() => expect(startDaemonCalls).toBe(1));
  });

  it('shows ready update banner with notes, installs, skips version, and switches channel', async () => {
    state.updateState = {
      kind: 'ready',
      version: '0.2.1',
      asset: 'Bridge_0.2.1_x64-setup.exe',
      file_path: 'C:\\temp\\Bridge_0.2.1_x64-setup.exe',
      sha256: 'a'.repeat(64),
      notes: '- Fleet Control polish\n- Bug fixes',
      html_url: 'https://github.com/LitrumCoder/Bridge/releases/tag/v0.2.1',
    };
    render(App);
    const banner = await screen.findByTestId('update-banner');
    expect(banner.textContent).toContain('0.2.1');

    // Expand release notes
    await fireEvent.click(screen.getByTestId('toggle-update-notes'));
    expect((await screen.findByTestId('update-notes')).textContent).toContain('Fleet Control polish');

    // Install (silent in-place upgrade is enabled by default)
    await fireEvent.click(screen.getByTestId('install-update'));
    await waitFor(() => expect(installUpdateCalls).toBe(1));
    expect(lastInstallSilent).toBe(true);

    // Skip version
    await fireEvent.click(screen.getByTestId('skip-update'));
    await waitFor(() => expect(state.skippedVersion).toBe('0.2.1'));
    await waitFor(() => expect(screen.queryByTestId('update-banner')).toBeNull());
  });

  it('checks updates, switches Stable/Beta channel, and toggles auto-update in settings', async () => {
    render(App);
    await fireEvent.click(document.querySelector('[data-section="settings"]')!);
    const toggle = await screen.findByTestId('auto-update-toggle');
    await fireEvent.click(toggle);
    await waitFor(() => expect(state.autoUpdate).toBe(false));

    await fireEvent.click(screen.getByTestId('channel-beta'));
    await waitFor(() => expect(state.updateChannel).toBe('beta'));

    await fireEvent.click(screen.getByTestId('check-updates'));
    await waitFor(() => expect(checkUpdateCalls).toBe(1));
    expect((await screen.findByTestId('update-status-text')).textContent).toContain('0.2.0');
  });
});
