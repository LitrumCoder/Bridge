<script lang="ts">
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

<h1>{t.logs.title}</h1>
<div class="card row">
  <label>
    {t.logs.filterLevel}
    <select bind:value={level} aria-label={t.logs.filterLevel}>
      <option value="ALL">{t.logs.allLevels}</option>
      <option value="INFO">INFO</option>
      <option value="WARN">WARN</option>
      <option value="ERROR">ERROR</option>
    </select>
  </label>
  <input placeholder={t.logs.search} bind:value={query} aria-label={t.logs.search} style="flex:1;min-width:160px" />
  <button onclick={copyLogs}>{copied ? t.logs.copied : t.logs.copy}</button>
</div>

{#if filtered.length === 0}
  <p class="muted">{t.logs.empty}</p>
{:else}
  <div class="card log-box">
    {#each filtered as entry (entry.seq)}
      <div class="log-row" data-testid="log-entry">
        <span class="muted">{formatTime(entry.timestamp_ms)}</span>
        <span class="lvl" class:warn={entry.level === 'WARN'} class:err={entry.level === 'ERROR'}>{entry.level}</span>
        <span class="muted">{entry.target}</span>
        <span>{entry.message}</span>
      </div>
    {/each}
  </div>
{/if}

<style>
  .log-box {
    max-height: 460px;
    overflow: auto;
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    font-size: 12px;
  }
  .log-row {
    display: grid;
    grid-template-columns: 76px 52px 150px 1fr;
    gap: 8px;
    padding: 3px 0;
    border-bottom: 1px solid var(--line);
  }
  .lvl {
    font-weight: 600;
  }
  .lvl.warn,
  .lvl.err {
    color: var(--warn);
  }
</style>
