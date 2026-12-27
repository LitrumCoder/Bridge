<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import SkyArt from '../components/SkyArt.svelte';
  import { daemon } from '../lib/daemon.svelte';
  import { settings } from '../lib/settings.svelte';

  const t = $derived(settings.t);
  let level = $state<'ALL' | 'INFO' | 'WARN' | 'ERROR'>('ALL');
  let query = $state('');
  let copied = $state(false);

  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return daemon.logs.filter((entry) => {
      if (level !== 'ALL' && entry.level !== level) return false;
      if (!q) return true;
      return (
        entry.message.toLowerCase().includes(q) ||
        entry.target.toLowerCase().includes(q) ||
        entry.level.toLowerCase().includes(q)
      );
    });
  });

  function formatTime(ms: number) {
    if (!ms) return '';
    return new Date(ms).toLocaleTimeString();
  }

  async function copyLogs() {
    const text = filtered
      .map((l) => `${formatTime(l.timestamp_ms)} [${l.level}] ${l.target}: ${l.message}`)
      .join('\n');
    try {
      await navigator.clipboard?.writeText(text);
      copied = true;
      setTimeout(() => (copied = false), 1500);
    } catch {
      // Clipboard may be unavailable in headless tests.
    }
  }
</script>

<h1>
  <Icon name="logs" size={23} />
  {t.logs.title}
</h1>

<div class="card warm row">
  <label>
    <strong>{t.logs.filterLevel}</strong>
    <select bind:value={level} aria-label={t.logs.filterLevel}>
      <option value="ALL">{t.logs.allLevels}</option>
      <option value="INFO">INFO</option>
      <option value="WARN">WARN</option>
      <option value="ERROR">ERROR</option>
    </select>
  </label>
  <input
    type="search"
    placeholder={t.logs.search}
    bind:value={query}
    aria-label={t.logs.search}
    style="flex:1;min-width:180px"
  />
  <button type="button" onclick={copyLogs}>
    <Icon name={copied ? 'check' : 'copy'} size={15} />
    {copied ? t.logs.copied : t.logs.copy}
  </button>
</div>

{#if filtered.length === 0}
  <div class="empty-card">
    <SkyArt variant="empty-cloud" width={132} />
    <p class="muted" style="margin:0">{t.logs.empty}</p>
  </div>
{:else}
  <div class="card log-box">
    {#each filtered as entry (entry.seq)}
      <div class="log-row" data-testid="log-entry">
        <span class="muted">{formatTime(entry.timestamp_ms)}</span>
        <span
          class="lvl"
          class:warn={entry.level === 'WARN'}
          class:err={entry.level === 'ERROR'}
          class:info={entry.level === 'INFO'}
        >
          {entry.level}
        </span>
        <span class="target muted">{entry.target}</span>
        <span class="msg">{entry.message}</span>
      </div>
    {/each}
  </div>
{/if}

<style>
  .log-box {
    max-height: 490px;
    overflow: auto;
    font-family: var(--font-mono);
    font-size: 12.5px;
    padding: 8px 12px;
  }

  .log-row {
    display: grid;
    grid-template-columns: 78px 56px 168px 1fr;
    gap: 10px;
    align-items: baseline;
    padding: 6px 2px;
    border-bottom: 1px solid var(--line-soft);
  }

  .log-row:last-child {
    border-bottom: none;
  }

  .lvl {
    font-weight: 800;
    font-size: 11px;
    padding: 1px 6px;
    border-radius: 6px;
    text-align: center;
    border: 1px solid var(--line-soft);
    background: var(--panel-warm);
  }

  .lvl.info {
    color: var(--ok);
    background: var(--ok-bg);
    border-color: var(--ok);
  }

  .lvl.warn {
    color: var(--warn);
    background: var(--warn-bg);
    border-color: var(--warn);
  }

  .lvl.err {
    color: var(--err);
    background: var(--err-bg);
    border-color: var(--err);
  }

  .target {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .msg {
    word-break: break-word;
  }
</style>
