<script lang="ts">
  import { onDestroy, onMount } from 'svelte';

  import Icon, { type IconName } from './components/Icon.svelte';
  import { base32 } from './lib/base32';
  import { daemon } from './lib/daemon.svelte';
  import { call } from './lib/ipc';
  import { settings } from './lib/settings.svelte';
  import { updater } from './lib/updater.svelte';
  import { formatBytes, formatEta, formatSpeed } from './lib/version';
  import Devices from './sections/Devices.svelte';
  import Files from './sections/Files.svelte';
  import Layout from './sections/Layout.svelte';
  import Logs from './sections/Logs.svelte';
  import Midi from './sections/Midi.svelte';
  import Network from './sections/Network.svelte';
  import Settings from './sections/Settings.svelte';

  type Section = 'devices' | 'layout' | 'files' | 'midi' | 'network' | 'logs' | 'settings';
  const navItems: Array<{ id: Section; icon: IconName }> = [
    { id: 'devices', icon: 'bee' },
    { id: 'layout', icon: 'layout' },
    { id: 'files', icon: 'files' },
    { id: 'midi', icon: 'midi' },
    { id: 'network', icon: 'doctor' },
    { id: 'logs', icon: 'logs' },
    { id: 'settings', icon: 'settings' },
  ];

  let current = $state<Section>('devices');
  let fallbackTarget = $state('');
  let showUpdateNotes = $state(false);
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

  const isWindows = $derived(daemon.caps?.os === 'windows');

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

  function toggleThemeQuick() {
    settings.setTheme(settings.theme === 'dark' ? 'light' : 'dark');
  }

  function badgeCount(sec: Section): number {
    if (sec === 'devices') return daemon.pendingPairings.length;
    if (sec === 'files') return daemon.pendingTransfers.length;
    if (sec === 'settings' && updater.status.kind === 'ready') return 1;
    return 0;
  }
</script>

<div class="shell">
  <nav>
    <div class="brand-row">
      <div class="brand-mark">
        <span class="bee-badge"><Icon name="bee" size={22} /></span>
        <div class="brand-copy">
          <span class="brand-name">Bridge</span>
          <span class="brand-ver mono">v{updater.version}</span>
        </div>
      </div>
      <button
        type="button"
        class="theme-toggle"
        title={settings.theme === 'dark' ? t.settings.light : t.settings.dark}
        aria-label={settings.theme === 'dark' ? t.settings.light : t.settings.dark}
        data-testid="quick-theme-toggle"
        onclick={toggleThemeQuick}
      >
        <Icon name={settings.theme === 'dark' ? 'sun' : 'moon'} size={15} />
      </button>
    </div>

    <div class="nav-list">
      {#each navItems as item (item.id)}
        {@const count = badgeCount(item.id)}
        <button
          type="button"
          class="nav-btn"
          class:active={current === item.id}
          onclick={() => (current = item.id)}
          data-section={item.id}
        >
          <Icon name={item.icon} size={17} />
          <span class="nav-label">{t.nav[item.id]}</span>
          {#if count > 0}
            <span class="nav-badge">{count}</span>
          {/if}
        </button>
      {/each}
    </div>

    <div class="nav-foot">
      {#if daemon.license}
        <button
          type="button"
          class="license-chip"
          onclick={() => (current = 'settings')}
        >
          <Icon name="crown" size={14} />
          <span>
            {daemon.license.tier === 'trial'
              ? `${t.license.tierTrial} (${t.license.trialShort.replace('{days}', String(daemon.license.trial_days_left))})`
              : daemon.license.tier === 'pro'
                ? t.license.tierPro
                : daemon.license.tier === 'team'
                  ? t.license.tierTeam
                  : t.license.tierFree}
          </span>
        </button>
      {/if}
      <div class="cursor-pill" data-testid="cursor">
        <Icon name="cursor" size={14} />
        <span>{cursorText}</span>
      </div>
    </div>
  </nav>

  <main>
    {#if daemon.down}
      <div class="card error row" role="alert">
        <Icon name="alert" size={18} />
        <span>{t.common.daemonDown}</span>
        <span class="spacer"></span>
        <button type="button" class="primary" onclick={() => daemon.startService()}>{t.common.startService}</button>
        <button type="button" onclick={() => daemon.refresh()}>{t.common.retry}</button>
      </div>
    {/if}

    {#if daemon.error && !daemon.down}
      <div class="card error row" role="alert">
        <Icon name="alert" size={16} />
        <span>{daemon.error}</span>
        <span class="spacer"></span>
        <button type="button" class="sm" onclick={() => (daemon.error = null)}>{t.common.dismiss}</button>
      </div>
    {/if}

    {#if daemon.shakeBanner}
      <div class="card accent-card row" data-testid="shake-banner">
        <Icon name="bee" size={20} />
        <strong>{t.cursor.shake} {daemon.shakeBanner}</strong>
      </div>
    {/if}

    {#if daemon.pingBanner}
      <div class="card accent-card row" data-testid="ping-banner">
        <Icon name="ping" size={18} />
        <strong>{t.cursor.pinged} {daemon.pingBanner}</strong>
      </div>
    {/if}

    {#if daemon.controlNotice}
      <div class="card row" class:ok={daemon.controlNotice.ok} class:warn={!daemon.controlNotice.ok} data-testid="control-notice">
        <Icon name={daemon.controlNotice.ok ? 'check' : 'alert'} size={16} />
        <span>{daemon.controlNotice.message}</span>
      </div>
    {/if}

    {#if daemon.caps && daemon.caps.notes.length > 0 && !daemon.dismissedNotes}
      <div class="card warm" data-testid="platform-notes">
        <div class="row">
          <Icon name="info" size={16} />
          <strong>{daemon.caps.os} ({daemon.caps.session})</strong>
          <span class="spacer"></span>
          <button type="button" class="sm" onclick={() => (daemon.dismissedNotes = true)}>{t.common.dismiss}</button>
        </div>
        <ul class="notes-list">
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
      {@const dl = updater.status}
      {@const pct = dl.total ? Math.min(100, Math.round((dl.downloaded / dl.total) * 100)) : 0}
      <div class="card accent-card col" data-testid="update-banner">
        <div class="row">
          <Icon name="download" size={18} />
          <strong>{t.updates.downloading} v{dl.version}</strong>
          {#if dl.total}
            <span class="pill honey">{pct}%</span>
          {/if}
          <span class="spacer"></span>
          <span class="muted mono">
            {formatBytes(dl.downloaded)}{dl.total ? ` / ${formatBytes(dl.total)}` : ''}
            {#if dl.bytes_per_sec} · {formatSpeed(dl.bytes_per_sec)}{/if}
            {#if dl.eta_secs != null} · ETA {formatEta(dl.eta_secs, settings.lang)}{/if}
          </span>
        </div>
        <div class="progress-track">
          <div class="progress-fill" style={`width:${pct}%`}></div>
        </div>
      </div>
    {:else if updater.status.kind === 'installing'}
      <div class="card accent-card row" data-testid="update-banner">
        <Icon name="update" size={18} />
        <strong>{t.updates.installing.replace('{version}', updater.status.version)}</strong>
      </div>
    {:else if updater.status.kind === 'ready' && updater.dismissedVersion !== updater.status.version}
      {@const ready = updater.status}
      <div class="card accent-card col" data-testid="update-banner">
        <div class="row">
          <span class="update-icon"><Icon name="update" size={16} /></span>
          <strong>{t.updates.ready}: v{ready.version}</strong>
          {#if updater.channel === 'beta'}
            <span class="pill warn">Beta</span>
          {/if}
          <span class="spacer"></span>
          {#if ready.notes}
            <button
              type="button"
              class="sm"
              data-testid="toggle-update-notes"
              onclick={() => (showUpdateNotes = !showUpdateNotes)}
            >
              <Icon name={showUpdateNotes ? 'chevron-down' : 'chevron-right'} size={14} />
              {t.updates.whatsNew.replace('{version}', ready.version)}
            </button>
          {/if}
          <button
            type="button"
            class="primary sm"
            onclick={() => updater.install()}
            data-testid="install-update"
          >
            {t.updates.installAndRestart}
          </button>
          <button
            type="button"
            class="sm"
            onclick={() => updater.skipVersion(ready.version)}
            data-testid="skip-update"
          >
            {t.updates.skipVersion}
          </button>
          <button
            type="button"
            class="sm"
            onclick={() => updater.dismiss()}
            data-testid="dismiss-update"
          >
            {t.updates.later}
          </button>
        </div>

        {#if isWindows}
          <label class="muted silent-opt">
            <input type="checkbox" bind:checked={updater.silentInstall} />
            {t.updates.silentInstall}
          </label>
        {/if}

        {#if showUpdateNotes && ready.notes}
          <pre class="release-notes" data-testid="update-notes">{ready.notes}</pre>
        {/if}
      </div>
    {/if}

    {#each daemon.pendingTransfers as tr (tr.id)}
      <div class="card accent-card row" data-testid="incoming-confirm">
        <Icon name="files" size={18} />
        <div>
          <strong>{t.files.incomingPrompt} {daemon.nameOf(tr.device)}</strong>:
          {tr.names.join(', ')} ({tr.items}, {formatBytes(tr.bytes)})
        </div>
        <span class="spacer"></span>
        <button type="button" class="primary sm" onclick={() => daemon.run({ AcceptTransfer: { id: tr.id } })}>
          {t.files.accept}
        </button>
        <button type="button" class="sm" onclick={() => daemon.run({ DeclineTransfer: { id: tr.id } })}>
          {t.files.decline}
        </button>
      </div>
    {/each}

    {#if current === 'devices'}
      <Devices onNavigate={(s) => (current = s)} />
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
      <Settings onNavigate={(s) => (current = s)} />
    {/if}
  </main>
</div>

<style>
  .shell {
    display: grid;
    grid-template-columns: 224px 1fr;
    min-height: 100vh;
  }

  nav {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 14px 12px;
    border-right: 1.5px solid var(--line);
    background: var(--sky);
    position: sticky;
    top: 0;
    height: 100vh;
  }

  .brand-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 2px 2px 6px;
  }

  .brand-mark {
    display: flex;
    align-items: center;
    gap: 9px;
  }

  .bee-badge {
    width: 36px;
    height: 36px;
    border-radius: 11px;
    background: var(--panel);
    border: 1.5px solid var(--line);
    box-shadow: var(--shadow-sm);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .brand-copy {
    display: flex;
    flex-direction: column;
    line-height: 1.1;
  }

  .brand-name {
    font-weight: 900;
    font-size: 17px;
    letter-spacing: -0.02em;
  }

  .brand-ver {
    font-size: 11px;
    opacity: 0.78;
  }

  .theme-toggle {
    width: 32px;
    height: 32px;
    padding: 0;
    border-radius: 9px;
    background: var(--panel);
  }

  .nav-list {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .nav-btn {
    width: 100%;
    justify-content: flex-start;
    padding: 8px 11px;
    border: 1.5px solid transparent;
    background: transparent;
    box-shadow: none;
    font-weight: 700;
    border-radius: 10px;
  }

  .nav-btn:hover {
    background: var(--panel-warm);
    border-color: var(--line);
    transform: none;
    box-shadow: none;
  }

  .nav-btn.active,
  .nav-btn.active:hover {
    background: var(--panel);
    border-color: var(--line);
    box-shadow: var(--shadow-sm);
    font-weight: 800;
  }

  .nav-label {
    flex: 1;
    text-align: left;
  }

  .nav-badge {
    min-width: 20px;
    height: 20px;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--honey);
    color: #16120f;
    border: 1.5px solid var(--line);
    font-size: 11px;
    font-weight: 800;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .nav-foot {
    margin-top: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .license-chip {
    justify-content: flex-start;
    padding: 6px 10px;
    font-size: 12px;
    background: var(--panel-warm);
    border-radius: 10px;
  }

  .cursor-pill {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 8px 10px;
    border-radius: 11px;
    background: var(--panel);
    border: 1.5px solid var(--line);
    box-shadow: var(--shadow-sm);
    font-size: 12px;
    font-weight: 700;
    line-height: 1.25;
  }

  main {
    padding: 22px 26px 36px;
    max-width: 1040px;
    width: 100%;
    margin: 0 auto;
  }

  .notes-list {
    margin: 8px 0 0;
    padding-left: 18px;
  }

  .capture-box {
    width: 100%;
    text-align: left;
    padding: 12px;
    border: 1.5px dashed var(--amber);
    border-radius: 10px;
    background: var(--panel-warm);
    box-shadow: none;
  }

  .update-icon {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    background: var(--honey);
    color: #16120f;
    border: 1.5px solid var(--line);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .silent-opt {
    font-size: 12px;
  }

  .release-notes {
    margin: 2px 0 0;
    padding: 10px 12px;
    border-radius: 10px;
    border: 1.5px solid var(--line);
    background: var(--panel);
    font-family: var(--font-sans);
    font-size: 12.5px;
    white-space: pre-wrap;
    line-height: 1.45;
  }

  @media (max-width: 780px) {
    .shell {
      grid-template-columns: 1fr;
    }
    nav {
      position: static;
      height: auto;
      border-right: none;
      border-bottom: 1.5px solid var(--line);
    }
    .nav-list {
      flex-direction: row;
      flex-wrap: wrap;
    }
    .nav-btn {
      width: auto;
    }
  }
</style>
