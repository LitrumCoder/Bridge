<script lang="ts">
  import { onDestroy } from 'svelte';

  import type { HintKey } from '../lib/i18n/ru';
  import { settings } from '../lib/settings.svelte';

  interface Props {
    term: HintKey;
  }

  let { term }: Props = $props();
  let open = $state(false);
  let alignRight = $state(false);
  let placeBelow = $state(false);
  let wrap: HTMLSpanElement | undefined = $state();

  const content = $derived(settings.t.hints[term]);

  function toggle() {
    if (!open && wrap && typeof window !== 'undefined') {
      const rect = wrap.getBoundingClientRect();
      alignRight = rect.left + 265 > window.innerWidth - 16;
      placeBelow = rect.top < 165;
    }
    open = !open;
  }

  function onDocPointerDown(e: PointerEvent) {
    if (open && wrap && !wrap.contains(e.target as Node)) {
      open = false;
    }
  }

  function onDocKeyDown(e: KeyboardEvent) {
    if (open && e.key === 'Escape') {
      open = false;
    }
  }

  $effect(() => {
    if (open) {
      document.addEventListener('pointerdown', onDocPointerDown);
      document.addEventListener('keydown', onDocKeyDown);
      return () => {
        document.removeEventListener('pointerdown', onDocPointerDown);
        document.removeEventListener('keydown', onDocKeyDown);
      };
    }
    return undefined;
  });

  onDestroy(() => {
    document.removeEventListener('pointerdown', onDocPointerDown);
    document.removeEventListener('keydown', onDocKeyDown);
  });
</script>

<span class="hint-wrap" bind:this={wrap}>
  <button
    type="button"
    class="hint-trigger"
    aria-label={content.title}
    aria-expanded={open}
    aria-haspopup="dialog"
    data-testid={`hint-btn-${term}`}
    onclick={toggle}
  >
    ?
  </button>
  {#if open}
    <div
      class="bubble"
      class:align-right={alignRight}
      class:place-below={placeBelow}
      role="dialog"
      aria-label={content.title}
      data-testid={`hint-bubble-${term}`}
    >
      <div class="bubble-head">
        <span class="bubble-title">{content.title}</span>
        <button
          type="button"
          class="bubble-close"
          aria-label={settings.t.common.close}
          onclick={() => (open = false)}
        >
          ×
        </button>
      </div>
      <p class="bubble-body">{content.body}</p>
      <svg
        class="bubble-tail"
        class:tail-right={alignRight}
        class:tail-top={placeBelow}
        width="18"
        height="12"
        viewBox="0 0 18 12"
        fill="none"
        aria-hidden="true"
      >
        <path d="M2 0L8.5 10.5L15 0" fill="#FFFDF8" stroke="#16120F" stroke-width="1.75" stroke-linejoin="round" />
        <path d="M0.5 0H16.5" stroke="#FFFDF8" stroke-width="3" />
      </svg>
    </div>
  {/if}
</span>

<style>
  .hint-wrap {
    position: relative;
    display: inline-flex;
    align-items: center;
    vertical-align: middle;
  }

  .hint-trigger {
    width: 20px;
    height: 20px;
    padding: 0;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 800;
    font-family: var(--font-comic);
    background: var(--panel-warm);
    color: var(--text);
    border: 1.5px solid var(--line);
    box-shadow: 1.5px 1.5px 0 var(--ink-shadow);
    line-height: 1;
  }

  :global(:root[data-theme='dark']) .hint-trigger {
    background: #273751;
    border-color: #6783aa;
    color: #f7c927;
  }

  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme='light'])) .hint-trigger {
      background: #273751;
      border-color: #6783aa;
      color: #f7c927;
    }
  }

  .hint-trigger:hover {
    background: var(--honey);
    color: #16120f;
    border-color: #16120f;
  }

  .bubble {
    position: absolute;
    bottom: calc(100% + 12px);
    left: -18px;
    z-index: 60;
    width: 270px;
    max-width: min(290px, 78vw);
    background: #fffdf8;
    color: #16120f;
    border: 1.75px solid #16120f;
    border-radius: 16px;
    padding: 11px 13px;
    filter: drop-shadow(3px 3px 0 #16120f);
    text-align: left;
    font-weight: 400;
    white-space: normal;
  }

  .bubble.align-right {
    left: auto;
    right: -14px;
  }

  .bubble.place-below {
    bottom: auto;
    top: calc(100% + 12px);
  }

  .bubble-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin-bottom: 5px;
  }

  .bubble-title {
    font-family: var(--font-comic);
    font-weight: 800;
    font-size: 12px;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    background: linear-gradient(transparent 58%, #f7c927 58%);
    padding: 0 3px;
  }

  .bubble-close {
    width: 20px;
    height: 20px;
    padding: 0;
    border-radius: 6px;
    border: 1.25px solid #16120f;
    background: #fff5d6;
    color: #16120f;
    box-shadow: none;
    font-size: 14px;
    line-height: 1;
  }

  .bubble-close:hover {
    background: #f7c927;
    transform: none;
    box-shadow: none;
  }

  .bubble-body {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.45;
    color: #261f19;
  }

  .bubble-tail {
    position: absolute;
    left: 19px;
    top: calc(100% - 1px);
    pointer-events: none;
  }

  .bubble-tail.tail-right {
    left: auto;
    right: 15px;
  }

  .bubble-tail.tail-top {
    top: auto;
    bottom: calc(100% - 1px);
    transform: scaleY(-1);
  }
</style>
