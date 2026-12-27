<script lang="ts">
  import { open } from '@tauri-apps/plugin-dialog';

  import Hint from '../components/Hint.svelte';
  import Icon from '../components/Icon.svelte';
  import { fingerprint } from '../lib/base32';
  import { daemon } from '../lib/daemon.svelte';
  import { setUiAutostart } from '../lib/ipc';
  import { type Lang, type Theme, settings } from '../lib/settings.svelte';
  import type { DaemonSettings, UpdateChannel } from '../lib/types';
  import { updater } from '../lib/updater.svelte';
  import { formatBytes, formatEta, formatSpeed } from '../lib/version';

  type Section = 'devices' | 'layout' | 'files' | 'midi' | 'network' | 'logs' | 'settings';

  interface Props {
    onNavigate?: (section: Section) => void;
  }

  let { onNavigate }: Props = $props();
  const t = $derived(settings.t);
  const themes: Array<{ id: Theme; icon: 'sun' | 'moon' | 'device' }> = [
    { id: 'light', icon: 'sun' },
    { id: 'dark', icon: 'moon' },
    { id: 'system', icon: 'device' },
  ];
  const channels: UpdateChannel[] = ['stable', 'beta'];

  let draft = $state<DaemonSettings | null>(null);
  let saved = $state(false);
  let licenseKey = $state('');
  let licenseFeedback = $state<string | null>(null);
  let showNotes = $state(false);

  const isWindows = $derived(daemon.caps?.os === 'windows');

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

  async function handleActivateLicense() {
    if (!licenseKey.trim()) return;
    licenseFeedback = null;
    const res = await daemon.activateLicense(licenseKey);
    if (res) {
      licenseKey = '';
      licenseFeedback = t.license.activatedMsg;
    }
  }

  async function handleClearLicense() {
    licenseFeedback = null;
    const res = await daemon.clearLicense();
    if (res) {
      licenseFeedback = t.license.clearedMsg;
    }
  }

  function tierLabel(tier: string): string {
    if (tier === 'trial') return t.license.tierTrial;
    if (tier === 'pro') return t.license.tierPro;
    if (tier === 'team') return t.license.tierTeam;
    return t.license.tierFree;
  }

  function reopenWizard() {
    settings.setWizardDismissed(false);
    onNavigate?.('devices');
  }
</script>

<h1>
  <Icon name="settings" size={23} />
  {t.settings.title}
</h1>

<!-- Appearance & Language -->
<h2>{t.settings.appearance}</h2>
<div class="card col">
  <div class="row">
    <strong class="setting-label">{t.settings.theme}</strong>
    <div class="segmented" role="radiogroup" aria-label={t.settings.theme}>
      {#each themes as th (th.id)}
        <button
          type="button"
          class:active={settings.theme === th.id}
          data-testid={`theme-${th.id}`}
          onclick={() => settings.setTheme(th.id)}
        >
          <Icon name={th.icon} size={14} />
          {t.settings[th.id]}
        </button>
      {/each}
    </div>
  </div>

  <div class="row">
    <strong class="setting-label">{t.settings.language}</strong>
    <select
      value={settings.lang}
      onchange={(e) => settings.setLang((e.currentTarget as HTMLSelectElement).value as Lang)}
      aria-label={t.settings.language}
      data-testid="lang-select"
    >
      <option value="ru">Русский</option>
      <option value="en">English</option>
    </select>

    <span class="spacer"></span>

    <button type="button" class="sm" data-testid="settings-reopen-wizard" onclick={reopenWizard}>
      <Icon name="wizard" size={14} />
      {t.wizard.reopen}
    </button>
  </div>
</div>

<!-- License Card -->
<h2>
  <Icon name="crown" size={18} />
  {t.license.title}
</h2>
<section class="card accent-card col" data-testid="license-card">
  {#if daemon.license}
    {@const lic = daemon.license}
    <div class="row">
      <span class="pill" class:honey={lic.active} class:soft={!lic.active} data-testid="license-tier">
        <Icon name="crown" size={13} />
        {tierLabel(lic.tier)}
      </span>
      {#if lic.tier === 'trial'}
        <strong>{t.license.trialDays.replace('{days}', String(lic.trial_days_left))}</strong>
      {:else if lic.holder}
        <strong>{t.license.holder}: {lic.holder}</strong>
      {/if}
      <span class="pill soft">
        {lic.max_devices === 0
          ? t.license.deviceLimitUnlimited
          : t.license.deviceLimitCount.replace('{max}', String(lic.max_devices))}
      </span>
      {#if lic.expired}
        <span class="pill warn">{t.license.expiredBadge}</span>
      {/if}
      <span class="spacer"></span>
      {#if lic.tier === 'free' || lic.tier === 'trial'}
        <a
          class="cta-link"
          href="https://github.com/LitrumCoder/Bridge#bridge-pro"
          target="_blank"
          rel="noreferrer"
          data-testid="upgrade-pro-cta"
        >
          <Icon name="spark" size={14} />
          {t.license.upgradeCta}
        </a>
      {/if}
    </div>

    <div class="pro-perks">
      <div class="muted" style="font-size:12px;font-weight:700;margin-bottom:4px">{t.license.includesTitle}</div>
      <div class="perk-list">
        <span class="perk"><Icon name="check" size={14} /> {t.license.featUnlimited}</span>
        <span class="perk"><Icon name="check" size={14} /> {t.license.featFleet}</span>
        <span class="perk"><Icon name="check" size={14} /> {t.license.featMidi}</span>
      </div>
    </div>

    <div class="row">
      <input
        type="text"
        placeholder={t.license.keyPlaceholder}
        bind:value={licenseKey}
        aria-label={t.license.title}
        data-testid="license-key-input"
        style="flex:1;min-width:220px"
        class="mono"
      />
      <button
        type="button"
        class="primary"
        disabled={!licenseKey.trim()}
        data-testid="activate-license-btn"
        onclick={() => void handleActivateLicense()}
      >
        <Icon name="license" size={15} />
        {t.license.activate}
      </button>
      {#if lic.tier !== 'free'}
        <button type="button" data-testid="clear-license-btn" onclick={() => void handleClearLicense()}>
          {t.license.clear}
        </button>
      {/if}
      {#if licenseFeedback}
        <span class="pill ok">{licenseFeedback}</span>
      {/if}
    </div>
  {/if}
</section>

<!-- General & Files -->
{#if draft}
  <h2>{t.settings.general}</h2>
  <div class="card col">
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

    <label>
      <input
        type="checkbox"
        checked={draft.clipboard_history_enabled}
        data-testid="settings-clipboard-history"
        onchange={(e) => {
          if (draft) {
            draft = { ...draft, clipboard_history_enabled: (e.currentTarget as HTMLInputElement).checked };
            void saveSettings(draft);
          }
        }}
      />
      {t.settings.clipboardHistory}
    </label>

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

    <div class="row" style="margin-top:4px">
      <strong>{t.settings.downloadDir}:</strong>
      <input type="text" bind:value={draft.download_dir} aria-label={t.settings.downloadDir} style="flex:1;min-width:200px" />
      <button type="button" onclick={pickDownloadDir}>{t.common.browse}</button>
    </div>
  </div>

  <!-- Hotkeys -->
  <h2>
    {t.settings.hotkeys}
    <Hint term="hotkeys" />
  </h2>
  <div class="card col">
    <div class="hotkey-grid">
      <label class="col" style="align-items:stretch">
        <span class="muted" style="font-size:12px;font-weight:700">{t.settings.hotkeyLock}</span>
        <input type="text" class="mono" bind:value={draft.hotkeys.lock} aria-label={t.settings.hotkeyLock} />
      </label>
      <label class="col" style="align-items:stretch">
        <span class="muted" style="font-size:12px;font-weight:700">{t.settings.hotkeyEmergency}</span>
        <input type="text" class="mono" bind:value={draft.hotkeys.emergency} aria-label={t.settings.hotkeyEmergency} />
      </label>
      <label class="col" style="align-items:stretch">
        <span class="muted" style="font-size:12px;font-weight:700">{t.settings.hotkeyGoto}</span>
        <input type="text" class="mono" bind:value={draft.hotkeys.goto_prefix} aria-label={t.settings.hotkeyGoto} />
      </label>
    </div>
    <div class="row">
      <button type="button" class="primary" onclick={() => draft && saveSettings(draft)} data-testid="save-settings">
        <Icon name="check" size={15} />
        {t.common.save}
      </button>
      {#if saved}
        <span class="pill ok">{t.settings.saved}</span>
      {/if}
    </div>
  </div>
{/if}

<!-- Device & Platform Caps -->
{#if daemon.status}
  <div class="card row">
    <strong>{t.settings.device}:</strong>
    <span>{daemon.status.name}</span>
    <span class="pill soft mono">{fingerprint(daemon.status.device_id)}</span>
    <Hint term="fingerprint" />
    <span class="muted mono">{daemon.status.listen}</span>
  </div>
{/if}

{#if daemon.caps}
  <div class="card row" data-testid="caps-summary">
    <strong>{t.settings.capabilities}:</strong>
    <span class="muted mono">
      {daemon.caps.os}/{daemon.caps.session} ·
      input {daemon.caps.input_capture && daemon.caps.input_inject ? '✓' : '×'} ·
      clipboard {daemon.caps.clipboard ? '✓' : '×'} ·
      drag {daemon.caps.drag ? '✓' : '×'} ·
      midi {daemon.caps.midi ? '✓' : '×'}
    </span>
    <Hint term={daemon.caps.os === 'macos' ? 'accessibility' : daemon.caps.os === 'linux' ? 'waylandPortal' : 'uipi'} />
  </div>
{/if}

<!-- Auto-Updater -->
<h2>
  <Icon name="update" size={18} />
  {t.updates.title}
  <Hint term="autoUpdate" />
</h2>
<section class="card col" data-testid="updates-card">
  <div class="row">
    <strong>{t.updates.currentVersion}:</strong>
    <span class="pill honey mono">v{updater.version}</span>
    <span class="spacer"></span>
    <span class="muted" style="font-size:12.5px;font-weight:700">{t.updates.channel}:</span>
    <div class="segmented" role="group" aria-label={t.updates.channel}>
      {#each channels as ch (ch)}
        <button
          type="button"
          class="sm"
          class:active={updater.channel === ch}
          data-testid={`channel-${ch}`}
          onclick={() => void updater.setChannel(ch)}
        >
          {ch === 'stable' ? t.updates.channelStable : t.updates.channelBeta}
        </button>
      {/each}
    </div>
    <button
      type="button"
      class="primary sm"
      onclick={() => updater.checkNow()}
      disabled={updater.status.kind === 'checking' || updater.status.kind === 'downloading' || updater.status.kind === 'installing'}
      data-testid="check-updates"
    >
      <Icon name="refresh" size={14} />
      {t.updates.checkNow}
    </button>
  </div>

  <label>
    <input
      type="checkbox"
      checked={updater.autoUpdate}
      onchange={(e) => updater.setAutoUpdate((e.currentTarget as HTMLInputElement).checked)}
      data-testid="auto-update-toggle"
    />
    {t.updates.autoCheck}
  </label>

  {#if isWindows}
    <label>
      <input type="checkbox" bind:checked={updater.silentInstall} data-testid="silent-install-toggle" />
      {t.updates.silentInstall}
    </label>
  {/if}

  {#if updater.skippedVersion}
    <div class="row" data-testid="skipped-version-row">
      <span class="pill warn">{t.updates.skippedNote.replace('{version}', updater.skippedVersion)}</span>
      <button type="button" class="sm" onclick={() => void updater.skipVersion(null)}>
        {t.updates.resetSkipped}
      </button>
    </div>
  {/if}

  <div class="update-box col" data-testid="update-status-text">
    {#if updater.status.kind === 'checking'}
      <span class="muted">{t.updates.checking}</span>
    {:else if updater.status.kind === 'upToDate'}
      <div class="row">
        <Icon name="check" size={15} />
        <span>{t.updates.upToDate} (<span class="mono">v{updater.status.current}</span>)</span>
      </div>
    {:else if updater.status.kind === 'downloading'}
      {@const dl = updater.status}
      {@const pct = dl.total ? Math.min(100, Math.round((dl.downloaded / dl.total) * 100)) : 0}
      <div class="row">
        <strong>{t.updates.downloading} v{dl.version}</strong>
        {#if dl.total}<span class="pill honey">{pct}%</span>{/if}
        <span class="spacer"></span>
        <span class="mono muted" style="font-size:12px">
          {formatBytes(dl.downloaded)}{dl.total ? ` / ${formatBytes(dl.total)}` : ''}
          {#if dl.bytes_per_sec} · {formatSpeed(dl.bytes_per_sec)}{/if}
          {#if dl.eta_secs != null} · ETA {formatEta(dl.eta_secs, settings.lang)}{/if}
        </span>
      </div>
      <div class="progress-track">
        <div class="progress-fill" style={`width:${pct}%`}></div>
      </div>
    {:else if updater.status.kind === 'installing'}
      <div class="row">
        <Icon name="update" size={15} />
        <strong>{t.updates.installing.replace('{version}', updater.status.version)}</strong>
      </div>
    {:else if updater.status.kind === 'ready'}
      {@const ready = updater.status}
      <div class="row">
        <strong>{t.updates.ready}: v{ready.version}</strong>
        <span class="spacer"></span>
        {#if ready.notes}
          <button type="button" class="sm" onclick={() => (showNotes = !showNotes)}>
            <Icon name={showNotes ? 'chevron-down' : 'chevron-right'} size={14} />
            {t.updates.whatsNew.replace('{version}', ready.version)}
          </button>
        {/if}
        <button type="button" class="primary sm" onclick={() => updater.install()}>
          {t.updates.installAndRestart}
        </button>
        <button type="button" class="sm" onclick={() => void updater.skipVersion(ready.version)}>
          {t.updates.skipVersion}
        </button>
      </div>
      {#if showNotes && ready.notes}
        <pre class="notes-pre">{ready.notes}</pre>
      {/if}
    {:else if updater.status.kind === 'error'}
      <span class="error">{t.updates.error}: {updater.status.message}</span>
    {:else}
      <span class="muted">{t.updates.currentVersion}: v{updater.version}</span>
    {/if}
  </div>
</section>

<style>
  .setting-label {
    min-width: 148px;
  }

  .cta-link {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 12px;
    border-radius: 9px;
    border: 1.5px solid var(--line);
    background: var(--honey);
    color: #16120f;
    text-decoration: none;
    font-weight: 800;
    font-size: 13px;
    box-shadow: var(--shadow-sm);
  }

  .cta-link:hover {
    background: var(--honey-hover);
  }

  .pro-perks {
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--panel);
    border: 1.5px solid var(--line-soft);
  }

  .perk-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12.5px;
  }

  .perk {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .hotkey-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(190px, 1fr));
    gap: 10px;
  }

  .update-box {
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--panel-warm);
    border: 1.5px solid var(--line-soft);
  }

  .notes-pre {
    margin: 4px 0 0;
    padding: 10px;
    border-radius: 8px;
    background: var(--panel);
    border: 1.5px solid var(--line);
    font-family: var(--font-sans);
    font-size: 12.5px;
    white-space: pre-wrap;
  }
</style>
