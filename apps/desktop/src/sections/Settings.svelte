<script lang="ts">
  import { open } from '@tauri-apps/plugin-dialog';

  import { fingerprint } from '../lib/base32';
  import { daemon } from '../lib/daemon.svelte';
  import { setUiAutostart } from '../lib/ipc';
  import { type Lang, type Theme, settings } from '../lib/settings.svelte';
  import { updater } from '../lib/updater.svelte';
  import type { DaemonSettings } from '../lib/types';

  const t = $derived(settings.t);
  const themes: Theme[] = ['system', 'light', 'dark'];

  let draft = $state<DaemonSettings | null>(null);
  let saved = $state(false);

  $effect(() => {
    const s = daemon.daemonSettings;
    if (s && !draft) {
      draft = { ...s, midi_allowed_ports: [...s.midi_allowed_ports], hotkeys: { ...s.hotkeys } };
    }
  });

  async function saveSettings(next: DaemonSettings) {
    saved = false;
    await setUiAutostart(next.autostart)
      .then(() => {
        daemon.uiAutostart = next.autostart;
      })
      .catch(() => {});
    if (await daemon.run({ UpdateSettings: next })) {
      draft = { ...next, midi_allowed_ports: [...next.midi_allowed_ports], hotkeys: { ...next.hotkeys } };
      saved = true;
    }
  }

  async function pickDownloadDir() {
    if (!draft) return;
    const picked = await open({ directory: true, multiple: false });
    if (typeof picked === 'string' && picked) {
      draft = { ...draft, download_dir: picked };
      await saveSettings(draft);
    }
  }
</script>

<h1>{t.settings.title}</h1>
<div class="card">
  <div class="row">
    <strong>{t.settings.theme}</strong>
    {#each themes as th (th)}
      <label><input type="radio" name="theme" checked={settings.theme === th} onchange={() => settings.setTheme(th)} /> {t.settings[th]}</label>
    {/each}
  </div>
  <div class="row" style="margin-top:8px">
    <strong>{t.settings.language}</strong>
    <select
      value={settings.lang}
      onchange={(e) => settings.setLang((e.currentTarget as HTMLSelectElement).value as Lang)}
      aria-label={t.settings.language}
    >
      <option value="ru">Русский</option>
      <option value="en">English</option>
    </select>
  </div>
</div>

{#if draft}
  <h2>{t.settings.general}</h2>
  <div class="card">
    <div class="row" style="margin-bottom:8px">
      <label>
        <input
          type="checkbox"
          checked={draft.autostart}
          onchange={(e) => {
            if (draft) {
              draft = { ...draft, autostart: (e.currentTarget as HTMLInputElement).checked };
              void saveSettings(draft);
            }
          }}
        />
        {t.settings.autostart}
      </label>
    </div>
    <div class="row" style="margin-bottom:8px">
      <label>
        <input
          type="checkbox"
          checked={draft.confirm_incoming_files}
          onchange={(e) => {
            if (draft) {
              draft = { ...draft, confirm_incoming_files: (e.currentTarget as HTMLInputElement).checked };
              void saveSettings(draft);
            }
          }}
        />
        {t.settings.confirmIncoming}
      </label>
    </div>
    <div class="row" style="margin-bottom:8px">
      <label>
        <input
          type="checkbox"
          checked={draft.hide_name}
          onchange={(e) => {
            if (draft) {
              draft = { ...draft, hide_name: (e.currentTarget as HTMLInputElement).checked };
              void saveSettings(draft);
            }
          }}
        />
        {t.settings.hideName}
      </label>
    </div>
    <div class="row" style="margin-bottom:8px">
      <label>
        <input
          type="checkbox"
          checked={draft.swap_ctrl_cmd}
          onchange={(e) => {
            if (draft) {
              draft = { ...draft, swap_ctrl_cmd: (e.currentTarget as HTMLInputElement).checked };
              void saveSettings(draft);
            }
          }}
        />
        {t.settings.swapCtrlCmd}
      </label>
    </div>
    <div class="row">
      <strong>{t.settings.downloadDir}:</strong>
      <input bind:value={draft.download_dir} aria-label={t.settings.downloadDir} style="flex:1;min-width:200px" />
      <button onclick={pickDownloadDir}>{t.common.browse}</button>
    </div>
  </div>

  <h2>{t.settings.hotkeys}</h2>
  <div class="card">
    <div class="row" style="margin-bottom:8px">
      <label>{t.settings.hotkeyLock} <input bind:value={draft.hotkeys.lock} aria-label={t.settings.hotkeyLock} /></label>
      <label>{t.settings.hotkeyEmergency} <input bind:value={draft.hotkeys.emergency} aria-label={t.settings.hotkeyEmergency} /></label>
      <label>{t.settings.hotkeyGoto} <input bind:value={draft.hotkeys.goto_prefix} aria-label={t.settings.hotkeyGoto} /></label>
    </div>
    <div class="row">
      <button class="primary" onclick={() => draft && saveSettings(draft)} data-testid="save-settings">{t.common.save}</button>
      {#if saved}<span class="muted">{t.settings.saved}</span>{/if}
    </div>
  </div>
{/if}

{#if daemon.status}
  <div class="card">
    <strong>{t.settings.device}:</strong>
    {daemon.status.name} · <span class="muted">{fingerprint(daemon.status.device_id)} · {daemon.status.listen}</span>
  </div>
{/if}

{#if daemon.caps}
  <div class="card" data-testid="caps-summary">
    <strong>{t.settings.capabilities}:</strong>
    <span class="muted">
      {daemon.caps.os}/{daemon.caps.session} ·
      input {daemon.caps.input_capture && daemon.caps.input_inject ? '✓' : '×'} ·
      clipboard {daemon.caps.clipboard ? '✓' : '×'} ·
      drag {daemon.caps.drag ? '✓' : '×'} ·
      midi {daemon.caps.midi ? '✓' : '×'}
    </span>
  </div>
{/if}

<h2>{t.updates.title}</h2>
<div class="card" data-testid="updates-card">
  <div class="row" style="margin-bottom:8px">
    <strong>{t.updates.currentVersion}:</strong>
    <span class="muted">v{updater.version}</span>
    <span style="flex:1"></span>
    <button onclick={() => updater.checkNow()} disabled={updater.status.kind === 'checking' || updater.status.kind === 'downloading'} data-testid="check-updates">
      {t.updates.checkNow}
    </button>
  </div>
  <div class="row" style="margin-bottom:8px">
    <label>
      <input
        type="checkbox"
        checked={updater.autoUpdate}
        onchange={(e) => updater.setAutoUpdate((e.currentTarget as HTMLInputElement).checked)}
        data-testid="auto-update-toggle"
      />
      {t.updates.autoCheck}
    </label>
  </div>
  <div class="row muted" data-testid="update-status-text">
    {#if updater.status.kind === 'checking'}
      {t.updates.checking}
    {:else if updater.status.kind === 'upToDate'}
      {t.updates.upToDate} (v{updater.status.current})
    {:else if updater.status.kind === 'downloading'}
      {t.updates.downloading} v{updater.status.version}
      {#if updater.status.total}
        ({Math.min(100, Math.round((updater.status.downloaded / updater.status.total) * 100))}%)
      {/if}
    {:else if updater.status.kind === 'ready'}
      <span>{t.updates.ready}: v{updater.status.version}</span>
      <span style="flex:1"></span>
      <button class="primary" onclick={() => updater.install()}>{t.updates.installAndRestart}</button>
    {:else if updater.status.kind === 'error'}
      <span>{t.updates.error}: {updater.status.message}</span>
    {/if}
  </div>
</div>
