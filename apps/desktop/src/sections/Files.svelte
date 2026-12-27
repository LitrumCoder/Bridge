<script lang="ts">
  import { open } from '@tauri-apps/plugin-dialog';

  import Icon from '../components/Icon.svelte';
  import SkyArt from '../components/SkyArt.svelte';
  import { base32 } from '../lib/base32';
  import { daemon } from '../lib/daemon.svelte';
  import { settings } from '../lib/settings.svelte';
  import { formatBytes } from '../lib/version';

  const t = $derived(settings.t);
  let to = $state('');
  let replayedId = $state<number | null>(null);

  const connected = $derived(daemon.devices.filter((d) => d.connected));
  const clipEnabled = $derived(daemon.daemonSettings?.clipboard_history_enabled ?? false);

  $effect(() => {
    if (!to && connected[0]) {
      to = base32(connected[0].id);
    }
  });

  async function send(directory: boolean) {
    const picked = await open({ multiple: !directory, directory });
    const paths = picked == null ? [] : Array.isArray(picked) ? picked : [picked];
    if (paths.length > 0 && to) {
      await daemon.run({ Send: { device: to, paths } });
    }
  }

  async function toggleClipboardHistory(enabled: boolean) {
    const cur = daemon.daemonSettings;
    if (!cur) return;
    await daemon.run({ UpdateSettings: { ...cur, clipboard_history_enabled: enabled } });
  }

  async function replayItem(id: number) {
    if (await daemon.replayClipboard(id)) {
      replayedId = id;
      setTimeout(() => {
        if (replayedId === id) replayedId = null;
      }, 1800);
    }
  }

  function percent(done: number, total: number) {
    return total > 0 ? Math.min(100, Math.round((done / total) * 100)) : 100;
  }

  function formatClipTime(ms: number): string {
    if (!ms) return '';
    return new Date(ms).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });
  }
</script>

<h1>
  <Icon name="files" size={23} />
  {t.files.title}
</h1>

<h2>
  <Icon name="folder" size={17} />
  {t.files.transfersTitle}
</h2>

<div class="row card warm">
  <label>
    <strong>{t.files.to}</strong>
    <select bind:value={to} aria-label={t.files.to}>
      {#each connected as d (base32(d.id))}
        <option value={base32(d.id)}>{d.name ?? base32(d.id).slice(0, 8)}</option>
      {/each}
    </select>
  </label>
  <button type="button" class="primary" disabled={!to} onclick={() => send(false)}>
    <Icon name="files" size={15} />
    {t.files.send}
  </button>
  <button type="button" disabled={!to} onclick={() => send(true)}>
    <Icon name="folder" size={15} />
    {t.files.sendFolder}
  </button>
</div>

{#each daemon.transfers as tr (tr.id)}
  {@const pct = percent(tr.done_bytes, tr.bytes)}
  <div class="card col" data-testid="transfer">
    <div class="row">
      <Icon name="files" size={17} />
      <strong>{tr.names.join(', ')}</strong>
      <span class="pill soft">{tr.outgoing ? t.files.outgoing : t.files.incoming}</span>
      <span class="muted">{daemon.nameOf(tr.device)} · {tr.items} · {formatBytes(tr.bytes)}</span>
      <span class="spacer"></span>
      <span class="pill" class:ok={tr.state === 'done'} class:honey={tr.state === 'running'}>
        {tr.state} ({pct}%)
      </span>
      {#if tr.state === 'pending'}
        <button type="button" class="primary sm" onclick={() => daemon.run({ AcceptTransfer: { id: tr.id } })}>
          {t.files.accept}
        </button>
        <button type="button" class="sm" onclick={() => daemon.run({ DeclineTransfer: { id: tr.id } })}>
          {t.files.decline}
        </button>
      {:else if tr.state === 'running'}
        <button type="button" class="sm" onclick={() => daemon.run({ CancelTransfer: { id: tr.id } })}>
          {t.files.cancel}
        </button>
      {/if}
    </div>
    <div class="progress-track">
      <div class="progress-fill" style={`width:${pct}%`}></div>
    </div>
  </div>
{:else}
  <div class="empty-card">
    <SkyArt variant="empty-cloud" width={136} />
    <p class="muted" style="margin:0">{t.files.none}</p>
  </div>
{/each}

<!-- Shared Clipboard History Panel -->
<h2>
  <Icon name="clipboard" size={17} />
  {t.files.clipboardTitle}
</h2>

<section class="card col" data-testid="clipboard-history">
  <div class="row">
    <label class="clip-toggle">
      <input
        type="checkbox"
        checked={clipEnabled}
        data-testid="clipboard-history-toggle"
        onchange={(e) => void toggleClipboardHistory((e.currentTarget as HTMLInputElement).checked)}
      />
      <strong>{t.files.clipboardToggle}</strong>
    </label>
    <span class="spacer"></span>
    {#if daemon.clipboardHistory.length > 0}
      <button
        type="button"
        class="sm"
        data-testid="clear-clipboard"
        onclick={() => void daemon.clearClipboardHistory()}
      >
        <Icon name="trash" size={14} />
        {t.files.clipboardClear}
      </button>
    {/if}
  </div>

  <div class="privacy-note">
    <Icon name="shield" size={15} />
    <span>{t.files.clipboardPrivacy}</span>
  </div>

  {#if !clipEnabled}
    <p class="muted" style="margin:4px 0 0">{t.files.clipboardDisabled}</p>
  {:else if daemon.clipboardHistory.length === 0}
    <p class="muted" style="margin:4px 0 0">{t.files.clipboardEmpty}</p>
  {:else}
    <div class="clip-list">
      {#each daemon.clipboardHistory.slice(0, 20) as entry (entry.id)}
        <div class="clip-item" data-testid="clipboard-entry">
          <div class="clip-body">
            <div class="clip-text">{entry.text}</div>
            <div class="clip-meta muted">
              <span class="pill soft">{entry.source_name || t.common.thisDevice}</span>
              <span class="mono">{formatClipTime(entry.timestamp_ms)}</span>
            </div>
          </div>
          <button
            type="button"
            class="sm"
            data-testid="replay-clipboard"
            onclick={() => void replayItem(entry.id)}
          >
            <Icon name={replayedId === entry.id ? 'check' : 'replay'} size={14} />
            {replayedId === entry.id ? t.files.clipboardSent : t.files.clipboardReplay}
          </button>
        </div>
      {/each}
    </div>
  {/if}
</section>

<style>
  .clip-toggle {
    cursor: pointer;
  }

  .privacy-note {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 11px;
    border-radius: 9px;
    background: var(--panel-warm);
    border: 1.5px solid var(--line-soft);
    font-size: 12.5px;
    color: var(--muted);
  }

  .clip-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .clip-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 9px 11px;
    border-radius: 10px;
    background: var(--panel-warm);
    border: 1.5px solid var(--line-soft);
  }

  .clip-body {
    min-width: 0;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .clip-text {
    font-family: var(--font-mono);
    font-size: 12.5px;
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 4.5em;
    overflow: hidden;
  }

  .clip-meta {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11.5px;
  }
</style>
