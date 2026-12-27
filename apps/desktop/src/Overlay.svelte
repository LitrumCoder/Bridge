<script lang="ts">
  import { listen, type UnlistenFn } from '@tauri-apps/api/event';
  import { onDestroy, onMount } from 'svelte';

  import Icon from './components/Icon.svelte';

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
        <div class="ring ring-outer"></div>
        <div class="ring ring-inner"></div>
        <div class="speech-bubble">
          <Icon name="bee" size={22} />
          <span class="label">{payload.label}</span>
          <svg class="tail" width="18" height="11" viewBox="0 0 18 11" fill="none" aria-hidden="true">
            <path d="M2 0L9 10L16 0" fill="#FFFDF5" stroke="#16120F" stroke-width="2" stroke-linejoin="round" />
            <path d="M1 0H17" stroke="#FFFDF5" stroke-width="2.5" />
          </svg>
        </div>
      </div>
    {:else if payload.kind === 'progress'}
      <div class="speech-bubble progress-bubble">
        <div class="progress-head">
          <Icon name="bee" size={18} />
          <span class="label">{payload.label}</span>
          <span class="pct">{payload.percent ?? 0}%</span>
        </div>
        <div class="bar-track">
          <div class="bar-fill" style={`width:${Math.min(100, payload.percent ?? 0)}%`}></div>
        </div>
      </div>
    {:else}
      <div class="speech-bubble edge-bubble">
        <Icon name="bee" size={19} />
        <span class="label">{payload.label}</span>
        <svg class="tail" width="16" height="10" viewBox="0 0 16 10" fill="none" aria-hidden="true">
          <path d="M2 0L8 9L14 0" fill="#FFFDF5" stroke="#16120F" stroke-width="2" stroke-linejoin="round" />
          <path d="M1 0H15" stroke="#FFFDF5" stroke-width="2.4" />
        </svg>
      </div>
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

  .speech-bubble {
    position: relative;
    padding: 8px 15px;
    border-radius: 999px;
    background: #fffdf5;
    color: #16120f;
    border: 2px solid #16120f;
    box-shadow: 3px 3px 0 #16120f;
    font-family: ui-rounded, 'Trebuchet MS', 'Segoe UI', system-ui, sans-serif;
    font-weight: 800;
    font-size: 13.5px;
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }

  .edge-bubble {
    background: #fffdf5;
  }

  .progress-bubble {
    border-radius: 16px;
    flex-direction: column;
    align-items: stretch;
    min-width: 190px;
    gap: 6px;
  }

  .progress-head {
    display: flex;
    align-items: center;
    gap: 7px;
  }

  .label {
    letter-spacing: 0.01em;
    max-width: 150px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pct {
    margin-left: auto;
    padding: 1px 7px;
    border-radius: 999px;
    background: #f7c927;
    border: 1.5px solid #16120f;
    font-size: 11.5px;
  }

  .bar-track {
    width: 100%;
    height: 8px;
    border-radius: 999px;
    background: #fff5d6;
    border: 1.5px solid #16120f;
    overflow: hidden;
  }

  .bar-fill {
    height: 100%;
    background: #f7c927;
    border-right: 1.5px solid #16120f;
  }

  .tail {
    position: absolute;
    left: 50%;
    top: calc(100% - 1px);
    transform: translateX(-50%);
  }

  .radar {
    position: relative;
    width: 224px;
    height: 224px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .ring {
    position: absolute;
    inset: 14px;
    border-radius: 50%;
    border: 3px solid #f7c927;
    box-shadow: 0 0 0 1.5px #16120f;
    animation: pulse 0.95s ease-out infinite;
  }

  .ring-inner {
    border-color: #8ee0ff;
    animation-delay: 0.35s;
  }

  @keyframes pulse {
    0% {
      transform: scale(0.45);
      opacity: 0.98;
    }
    100% {
      transform: scale(1.08);
      opacity: 0;
    }
  }
</style>
