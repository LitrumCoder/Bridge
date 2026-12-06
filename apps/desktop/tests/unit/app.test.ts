import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import App from '../../src/App.svelte';
import { base32 } from '../../src/lib/base32';
import { daemon } from '../../src/lib/daemon.svelte';
import { LAPTOP, type MockState, handle, initialState } from '../../src/lib/mock';
import { settings } from '../../src/lib/settings.svelte';
import type { Request } from '../../src/lib/types';

let requests: Request[] = [];
let state: MockState;
let startDaemonCalls = 0;

beforeEach(() => {
  state = initialState();
  requests = [];
  startDaemonCalls = 0;
  daemon.dismissedNotes = false;
  settings.setLang('en');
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
    return null;
  });
});

afterEach(() => {
  daemon.stop();
  cleanup();
  clearMocks();
});

describe('App', () => {
  it('lists paired devices and the cursor location from daemon events', async () => {
    render(App);
    expect(await screen.findByText('laptop')).toBeTruthy();
    expect(screen.getByText('phone')).toBeTruthy();
    await waitFor(() => expect(screen.getByTestId('cursor').textContent).toContain('laptop'));
  });

  it('sends SetPermissions with the toggled permission', async () => {
    render(App);
    await screen.findByText('laptop');
    const boxes = screen.getAllByLabelText('MIDI');
    await fireEvent.click(boxes[0]!);
    await waitFor(() =>
      expect(requests).toContainEqual({ SetPermissions: { device: base32(LAPTOP), granted: [1, 2, 3, 4] } }),
    );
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
    await fireEvent.click(screen.getByText(settings.t.devices.pairWith, { selector: 'button.primary' }));
    await waitFor(() =>
      expect(requests).toContainEqual({ Pair: { target: { Uri: 'bridge://pair?d=abc&c=123' }, code: '' } }),
    );
  });

  it('pauses and resumes from the network section', async () => {
    render(App);
    await fireEvent.click(await screen.findByText('Network', { selector: 'button' }));
    await fireEvent.click(await screen.findByText('Pause'));
    await waitFor(() => expect(screen.getByTestId('state').textContent).toBe(settings.t.common.paused));
    await fireEvent.click(screen.getByText('Resume'));
    await waitFor(() => expect(requests).toContain('Resume'));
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

  it('shows shake locator toast when Shake event arrives', async () => {
    render(App);
    await screen.findByText('laptop');
    daemon.apply({ Shake: { device: LAPTOP } });
    const banner = await screen.findByTestId('shake-banner');
    expect(banner.textContent).toContain('laptop');
  });

  it('filters daemon logs in the Logs section', async () => {
    render(App);
    await fireEvent.click(await screen.findByText('Logs', { selector: 'button' }));
    expect((await screen.findAllByTestId('log-entry')).length).toBe(2);
    const levelSelect = screen.getByLabelText('Level');
    await fireEvent.change(levelSelect, { target: { value: 'WARN' } });
    await waitFor(() => expect(screen.getAllByTestId('log-entry').length).toBe(1));
  });

  it('updates MIDI port sharing and jitter buffer settings', async () => {
    render(App);
    await fireEvent.click(await screen.findByText('MIDI', { selector: 'button' }));
    await screen.findByText('Keystation 49');
    const portBox = screen.getByLabelText(/Pad|Keystation 49/) as HTMLInputElement;
    await fireEvent.click(portBox);
    await waitFor(() =>
      expect(requests.some((r) => typeof r === 'object' && 'UpdateSettings' in r)).toBe(true),
    );
  });

  it('edits physical screen size in Layout and saves', async () => {
    render(App);
    await fireEvent.click(await screen.findByText('Layout', { selector: 'button' }));
    const rects = await waitFor(() => {
      const els = document.querySelectorAll('svg.editor rect');
      expect(els.length).toBeGreaterThan(0);
      return els;
    });
    await fireEvent.click(rects[0]!);
    const wInput = await screen.findByLabelText('Width (mm)');
    await fireEvent.input(wInput, { target: { value: '620' } });
    await fireEvent.click(screen.getByText('Apply size'));
    await fireEvent.click(screen.getByTestId('save-layout'));
    await waitFor(() => expect(requests.some((r) => typeof r === 'object' && 'SetLayout' in r)).toBe(true));
  });

  it('updates settings via UpdateSettings', async () => {
    render(App);
    await fireEvent.click(await screen.findByText('Settings', { selector: 'button' }));
    const autostartBox = await screen.findByLabelText(settings.t.settings.autostart);
    await fireEvent.click(autostartBox);
    await waitFor(() =>
      expect(
        requests.some(
          (r) => typeof r === 'object' && 'UpdateSettings' in r && r.UpdateSettings.autostart === true,
        ),
      ).toBe(true),
    );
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
});
