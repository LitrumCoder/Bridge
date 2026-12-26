<script lang="ts">
  import { onDestroy, onMount } from 'svelte';

  import { base32 } from './lib/base32';
  import { daemon } from './lib/daemon.svelte';
  import { call } from './lib/ipc';
  import { settings } from './lib/settings.svelte';
  import { updater } from './lib/updater.svelte';
  import Devices from './sections/Devices.svelte';
  import Files from './sections/Files.svelte';
  import Layout from './sections/Layout.svelte';
  import Logs from './sections/Logs.svelte';
  import Midi from './sections/Midi.svelte';
  import Network from './sections/Network.svelte';
  import Settings from './sections/Settings.svelte';

  type Section = 'devices' | 'layout' | 'files' | 'midi' | 'network' | 'logs' | 'settings';
  const sections: Section[] = ['devices', 'layout', 'files', 'midi', 'network', 'logs', 'settings'];
  let current = $state<Section>('devices');
  let fallbackTarget = $state('');
  const t = $derived(settings.t);

  onMount(() => {
    daemon.start();
    void updater.start();
  });
  onDestroy(() => {
    daemon.stop();
    updater.stop();
  });

  const cursorText = $derived.by(() => {
    const c = daemon.cursor;
    if (c.kind === 'on') return `${t.cursor.on} ${daemon.nameOf(c.device)}`;
    if (c.kind === 'locked') return t.cursor.locked;
    return t.cursor.here;
  });

  const HID_CODES: Record<string, number> = {
    Enter: 0x28,
    Escape: 0x29,
    Backspace: 0x2a,
    Tab: 0x2b,
    Space: 0x2c,
    ControlLeft: 0xe0,
    ShiftLeft: 0xe1,
    AltLeft: 0xe2,
    MetaLeft: 0xe3,
    ControlRight: 0xe4,
    ShiftRight: 0xe5,
    AltRight: 0xe6,
    MetaRight: 0xe7,
  };

  function keyToHid(code: string): number | null {
    if (code in HID_CODES) return HID_CODES[code] ?? null;
    if (code.startsWith('Key') && code.length === 4) {
      return 0x04 + (code.charCodeAt(3) - 65);
    }
    if (code.startsWith('Digit') && code.length === 6) {
      const n = code.charCodeAt(5) - 48;
      return n === 0 ? 0x27 : 0x1e + (n - 1);
    }
    if (code.startsWith('F')) {
      const f = Number.parseInt(code.slice(1), 10);
      if (f >= 1 && f <= 12) return 0x3a + (f - 1);
    }
    return null;
  }

  function formatBytes(n: number) {
    const units = ['B', 'KB', 'MB', 'GB', 'TB'];
    let i = 0;
    while (n >= 1024 && i < units.length - 1) {
      n /= 1024;
      i++;
    }
    return `${n.toFixed(i ? 1 : 0)} ${units[i]}`;
  }

  function switchFallback(device: string | null) {
    fallbackTarget = device ?? '';
    void daemon.run({ SwitchToDevice: { device } });
  }

  function onFallbackKey(e: KeyboardEvent, down: boolean) {
    const usage = keyToHid(e.code);
    if (usage == null) return;
    e.preventDefault();
    void call({ InjectFallback: { Key: { usage, down, repeat: e.repeat } } }).catch(() => {});
  }

  function onFallbackMove(e: PointerEvent) {
    if (e.movementX === 0 && e.movementY === 0) return;
    void call({ InjectFallback: { Motion: { dx: Math.round(e.movementX), dy: Math.round(e.movementY) } } }).catch(() => {});
  }

  function onFallbackButton(e: PointerEvent, down: boolean) {
    void call({ InjectFallback: { Button: { button: e.button, down } } }).catch(() => {});
  }

  function onFallbackWheel(e: WheelEvent) {
    e.preventDefault();
    void call({
      InjectFallback: { Wheel: { dx: Math.round(e.deltaX), dy: Math.round(-e.deltaY) } },
    }).catch(() => {});
  }
</script>

<div class="shell">
  <nav>
    <div class="brand">Bridge</div>
    {#each sections as s (s)}
      <button class:active={current === s} onclick={() => (current = s)} data-section={s}>{t.nav[s]}</button>
    {/each}
    <div class="status muted" data-testid="cursor">{cursorText}</div>
  </nav>
  <main>
    {#if daemon.down}
      <div class="card error row" role="alert">
        <span>{t.common.daemonDown}</span>
        <span style="flex:1"></span>
        <button class="primary" onclick={() => daemon.startService()}>{t.common.startService}</button>
        <button onclick={() => daemon.refresh()}>{t.common.retry}</button>
      </div>
    {/if}
    {#if daemon.error && !daemon.down}
      <div class="card error" role="alert">{daemon.error}</div>
    {/if}
    {#if daemon.shakeBanner}
      <div class="card" data-testid="shake-banner">
        <strong>{t.cursor.shake} {daemon.shakeBanner}</strong>
      </div>
    {/if}
    {#if daemon.caps && daemon.caps.notes.length > 0 && !daemon.dismissedNotes}
      <div class="card" data-testid="platform-notes">
        <div class="row">
          <strong>{daemon.caps.os} ({daemon.caps.session})</strong>
          <span style="flex:1"></span>
          <button onclick={() => (daemon.dismissedNotes = true)}>{t.common.dismiss}</button>
        </div>
        <ul>
          {#each daemon.caps.notes as note, idx (idx)}
            <li class="muted">{note}</li>
          {/each}
        </ul>
      </div>
    {/if}
    {#if daemon.caps?.hotkey_fallback_needed}
      <div class="card" data-testid="wayland-fallback">
        <div class="row">
          <strong>{t.fallback.title}</strong>
          <select
            value={fallbackTarget}
            onchange={(e) => switchFallback((e.currentTarget as HTMLSelectElement).value || null)}
            aria-label={t.fallback.target}
          >
            <option value="">{t.fallback.local}</option>
            {#each daemon.devices.filter((d) => d.connected) as d (base32(d.id))}
              <option value={base32(d.id)}>{d.name ?? base32(d.id).slice(0, 8)}</option>
            {/each}
          </select>
        </div>
        <p class="muted" style="margin:6px 0">{t.fallback.hint}</p>
        <button
          type="button"
          class="capture-box"
          aria-label={t.fallback.captureArea}
          onkeydown={(e) => onFallbackKey(e, true)}
          onkeyup={(e) => onFallbackKey(e, false)}
          onpointermove={onFallbackMove}
          onpointerdown={(e) => onFallbackButton(e, true)}
          onpointerup={(e) => onFallbackButton(e, false)}
          onwheel={onFallbackWheel}
        >
          {t.fallback.captureArea}
        </button>
      </div>
    {/if}
    {#if updater.status.kind === 'downloading'}
      <div class="card row" data-testid="update-banner">
        <strong>{t.updates.downloading} v{updater.status.version}</strong>
        {#if updater.status.total}
          <span class="muted">{Math.min(100, Math.round((updater.status.downloaded / updater.status.total) * 100))}%</span>
        {/if}
        <span style="flex:1"></span>
        <span class="muted">{formatBytes(updater.status.downloaded)}</span>
      </div>
    {:else if updater.status.kind === 'ready' && updater.dismissedVersion !== updater.status.version}
      <div class="card row" data-testid="update-banner">
        <strong>{t.updates.ready}: v{updater.status.version}</strong>
        <span style="flex:1"></span>
        <button class="primary" onclick={() => updater.install()} data-testid="install-update">
          {t.updates.installAndRestart}
        </button>
        <button onclick={() => updater.dismiss()} data-testid="dismiss-update">{t.updates.later}</button>
      </div>
    {/if}
    {#each daemon.pendingTransfers as tr (tr.id)}
      <div class="card row" data-testid="incoming-confirm">
        <div>
          <strong>{t.files.incomingPrompt} {daemon.nameOf(tr.device)}</strong>:
          {tr.names.join(', ')} ({tr.items}, {formatBytes(tr.bytes)})
        </div>
        <span style="flex:1"></span>
        <button class="primary" onclick={() => daemon.run({ AcceptTransfer: { id: tr.id } })}>{t.files.accept}</button>
        <button onclick={() => daemon.run({ DeclineTransfer: { id: tr.id } })}>{t.files.decline}</button>
      </div>
    {/each}
    {#if current === 'devices'}
      <Devices />
    {:else if current === 'layout'}
      <Layout />
    {:else if current === 'files'}
      <Files />
    {:else if current === 'midi'}
      <Midi />
    {:else if current === 'network'}
      <Network />
    {:else if current === 'logs'}
      <Logs />
    {:else}
      <Settings />
    {/if}
  </main>
</div>

<style>
  .shell {
    display: grid;
    grid-template-columns: 190px 1fr;
    min-height: 100vh;
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 12px 8px;
    border-right: 1px solid var(--line);
    background: var(--panel);
  }
  nav button {
    text-align: left;
    border: none;
    background: transparent;
  }
  nav button.active {
    background: var(--bg);
    font-weight: 600;
  }
  .brand {
    font-weight: 700;
    font-size: 16px;
    padding: 4px 12px 12px;
  }
  .status {
    margin-top: auto;
    padding: 8px 12px;
    font-size: 12px;
  }
  main {
    padding: 20px 24px;
    max-width: 920px;
  }
  .capture-box {
    width: 100%;
    text-align: left;
    padding: 12px;
    border: 1px dashed var(--accent);
    border-radius: 6px;
    background: var(--bg);
    outline: none;
  }
  .capture-box:focus {
    box-shadow: 0 0 0 2px var(--accent);
  }
</style>
