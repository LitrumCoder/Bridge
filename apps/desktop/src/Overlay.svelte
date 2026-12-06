<script lang="ts">
  import { listen, type UnlistenFn } from '@tauri-apps/api/event';
  import { onDestroy, onMount } from 'svelte';

  interface OverlayPayload {
    kind: 'edge' | 'shake' | 'progress';
    label: string;
    percent?: number;
  }

  let payload = $state<OverlayPayload | null>(null);
  let unlisten: UnlistenFn | null = null;

  onMount(() => {
    document.documentElement.style.background = 'transparent';
    document.body.style.background = 'transparent';
    void listen<OverlayPayload>('bridge-overlay', (e) => {
      payload = e.payload;
    })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
  });

  onDestroy(() => {
    if (unlisten) unlisten();
  });
</script>

{#if payload}
  <div class="overlay-root">
    {#if payload.kind === 'shake'}
      <div class="radar">
        <div class="ring"></div>
        <div class="pill">{payload.label}</div>
      </div>
    {:else if payload.kind === 'progress'}
      <div class="pill">
        <span>{payload.label}</span>
        <strong>{payload.percent ?? 0}%</strong>
      </div>
    {:else}
      <div class="edge-pill">{payload.label}</div>
    {/if}
  </div>
{/if}

<style>
  .overlay-root {
    width: 100vw;
    height: 100vh;
    display: flex;
    align-items: center;
    justify-content: center;
    pointer-events: none;
    background: transparent;
  }
  .edge-pill,
  .pill {
    padding: 8px 16px;
    border-radius: 999px;
    background: rgba(24, 30, 42, 0.88);
    color: #fff;
    border: 2px solid #5b8def;
    font-weight: 600;
    box-shadow: 0 0 18px rgba(91, 141, 239, 0.55);
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .radar {
    position: relative;
    width: 220px;
    height: 220px;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .ring {
    position: absolute;
    inset: 12px;
    border-radius: 50%;
    border: 3px solid #5b8def;
    animation: pulse 0.9s ease-out infinite;
  }
  @keyframes pulse {
    0% {
      transform: scale(0.5);
      opacity: 0.95;
    }
    100% {
      transform: scale(1.1);
      opacity: 0;
    }
  }
</style>
