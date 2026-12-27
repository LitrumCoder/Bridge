<script lang="ts">
  import { base32, sameId } from '../lib/base32';
  import { daemon } from '../lib/daemon.svelte';
  import { settings } from '../lib/settings.svelte';
  import type { PeerStatus } from '../lib/types';
  import { platformIcon, platformLabel } from '../lib/version';
  import Icon from './Icon.svelte';
  import SkyArt from './SkyArt.svelte';

  interface Props {
    onFocusPeer?: (peer: PeerStatus) => void;
  }

  let { onFocusPeer }: Props = $props();
  const t = $derived(settings.t);

  const peers = $derived(daemon.status?.peers ?? []);
  const cursorOnLocal = $derived(daemon.cursor.kind === 'here' || daemon.cursor.kind === 'locked');

  function isCursorOnPeer(peer: PeerStatus): boolean {
    return daemon.cursor.kind === 'on' && sameId(daemon.cursor.device, peer.id);
  }

  // Computes evenly spaced peer positions along a gentle sky arc around the hub.
  const positionedPeers = $derived.by(() => {
    const count = peers.length;
    if (count === 0) return [];
    const presets: Array<{ x: number; y: number }> =
      count === 1
        ? [{ x: 75, y: 50 }]
        : count === 2
          ? [
              { x: 22, y: 30 },
              { x: 78, y: 30 },
            ]
          : count === 3
            ? [
                { x: 20, y: 28 },
                { x: 80, y: 28 },
                { x: 78, y: 74 },
              ]
            : peers.map((_, idx) => {
                const angle = (-Math.PI * 0.78) + (idx / Math.max(1, count - 1)) * (Math.PI * 1.56);
                return {
                  x: Math.round(50 + Math.cos(angle) * 34),
                  y: Math.round(52 + Math.sin(angle) * 31),
                };
              });
    return peers.map((peer, idx) => ({
      peer,
      pos: presets[idx] ?? { x: 78, y: 50 },
    }));
  });

  const hubPos = $derived(peers.length === 1 ? { x: 25, y: 50 } : { x: 50, y: 56 });
</script>

<section class="card sky-map" data-testid="cloud-map">
  <div class="map-header">
    <span class="map-heading">
      <Icon name="cloud" size={16} />
      {t.devices.mapTitle}
    </span>
    <span class="map-sub">{t.devices.mapHint}</span>
  </div>

  <div class="sky-stage">
    <!-- Subtle twilight stars visible only in Dusk Hive dark mode -->
    <svg class="dusk-stars" viewBox="0 0 800 240" preserveAspectRatio="none" aria-hidden="true">
      <circle cx="88" cy="36" r="1.8" fill="#FFF8E7" opacity="0.65" />
      <circle cx="242" cy="24" r="1.3" fill="#F7C927" opacity="0.7" />
      <circle cx="420" cy="42" r="2" fill="#FFF8E7" opacity="0.55" />
      <circle cx="576" cy="22" r="1.5" fill="#E8A87C" opacity="0.65" />
      <circle cx="718" cy="48" r="1.8" fill="#FFF8E7" opacity="0.6" />
      <circle cx="145" cy="188" r="1.4" fill="#F7C927" opacity="0.5" />
      <circle cx="640" cy="196" r="1.6" fill="#FFF8E7" opacity="0.5" />
    </svg>
    <!-- Subtle sunlit decorative SVG clouds positioned in open sky gaps -->
    <div class="deco-cloud c1"><SkyArt width={108} /></div>
    <div class="deco-cloud c2"><SkyArt width={88} /></div>
    <div class="deco-cloud c3"><SkyArt width={104} /></div>

    {#if peers.length === 0}
      <div class="map-empty">
        <SkyArt variant="empty-cloud" width={150} />
        <p>{t.devices.mapEmpty}</p>
      </div>
    {:else}
      <!-- Live connection arcs between local hub and connected peers -->
      <svg class="arcs" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
        {#each positionedPeers as { peer, pos } (base32(peer.id))}
          {@const active = isCursorOnPeer(peer)}
          {@const midX = (hubPos.x + pos.x) / 2}
          {@const midY = Math.min(hubPos.y, pos.y) - 10}
          <path
            d={`M ${hubPos.x} ${hubPos.y} Q ${midX} ${midY} ${pos.x} ${pos.y}`}
            class="arc"
            class:arc-active={active}
            class:arc-paused={peer.state === 'Paused'}
          />
        {/each}
      </svg>

      <!-- Hub node (this computer) -->
      <div
        class="map-node hub"
        class:cursor-here={cursorOnLocal}
        style={`left:${hubPos.x}%;top:${hubPos.y}%`}
        data-testid="map-hub"
      >
        <div class="node-icon honey-bg">
          <Icon name="bee" size={20} />
        </div>
        <div class="node-meta">
          <span class="node-title">{daemon.status?.name ?? 'Bridge'} · {t.common.thisDevice}</span>
          <span class="node-chips">
            {#if cursorOnLocal}
              <span class="mini-chip honey"><Icon name="cursor" size={11} /></span>
            {/if}
            <span class="mini-chip">{daemon.status?.network_profile ?? 'LAN'}</span>
          </span>
        </div>
      </div>

      <!-- Connected peer nodes -->
      {#each positionedPeers as { peer, pos } (base32(peer.id))}
        {@const active = isCursorOnPeer(peer)}
        <button
          type="button"
          class="map-node peer"
          class:cursor-here={active}
          class:paused={peer.state === 'Paused'}
          style={`left:${pos.x}%;top:${pos.y}%`}
          data-testid="map-peer"
          onclick={() => onFocusPeer?.(peer)}
        >
          <div class="node-icon">
            <Icon name={platformIcon(peer.platform)} size={18} />
          </div>
          <div class="node-meta">
            <span class="node-title">{peer.name} · {platformLabel(peer.platform)}</span>
            <span class="node-chips">
              {#if active}
                <span class="mini-chip honey" title={t.devices.cursorHereBadge}>
                  <Icon name="bee" size={12} />
                </span>
              {/if}
              {#if peer.rtt_us != null}
                <span class="mini-chip ok">{(peer.rtt_us / 1000).toFixed(1)} {t.common.msUnit}</span>
              {/if}
              {#if peer.telemetry?.battery_percent != null}
                <span class="mini-chip">
                  <Icon name={peer.telemetry.battery_charging ? 'battery-charging' : 'battery'} size={11} />
                  {peer.telemetry.battery_percent}%
                </span>
              {/if}
            </span>
          </div>
        </button>
      {/each}
    {/if}
  </div>
</section>

<style>
  .sky-map {
    background: var(--sky);
    padding: 12px 14px;
    overflow: hidden;
  }

  .map-header {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    margin-bottom: 10px;
  }

  .map-heading {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-weight: 800;
    font-size: 13.5px;
    color: var(--text);
  }

  .map-sub {
    font-size: 12px;
    color: var(--text);
    opacity: 0.78;
  }

  .sky-stage {
    position: relative;
    min-height: 225px;
    border-radius: 12px;
    border: 1.5px solid var(--line);
    background: linear-gradient(180deg, var(--sky) 0%, var(--bg) 100%);
    overflow: hidden;
  }

  .dusk-stars {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
    opacity: 0;
  }

  :global(:root[data-theme='dark']) .dusk-stars {
    opacity: 1;
  }

  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme='light'])) .dusk-stars {
      opacity: 1;
    }
  }

  .deco-cloud {
    position: absolute;
    pointer-events: none;
    opacity: 0.88;
  }

  .deco-cloud.c1 {
    top: 6px;
    left: 36%;
  }

  .deco-cloud.c2 {
    top: 108px;
    right: 3%;
  }

  .deco-cloud.c3 {
    bottom: 6px;
    left: 5%;
  }

  .arcs {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
  }

  .arc {
    fill: none;
    stroke: var(--line);
    stroke-width: 0.55;
    stroke-dasharray: 2 1.6;
    opacity: 0.7;
  }

  .arc-active {
    stroke: var(--amber);
    stroke-width: 0.95;
    stroke-dasharray: 3 1.4;
    opacity: 1;
    animation: beeFlight 1.4s linear infinite;
  }

  .arc-paused {
    opacity: 0.32;
  }

  @keyframes beeFlight {
    from {
      stroke-dashoffset: 8.8;
    }
    to {
      stroke-dashoffset: 0;
    }
  }

  .map-node {
    position: absolute;
    transform: translate(-50%, -50%);
    display: inline-flex;
    align-items: center;
    gap: 9px;
    padding: 8px 11px;
    border-radius: 14px;
    background: var(--panel);
    border: 1.5px solid var(--line);
    box-shadow: var(--shadow-sm);
    max-width: 220px;
    text-align: left;
  }

  .map-node.peer:hover {
    transform: translate(-50%, calc(-50% - 2px));
    background: var(--panel-warm);
    box-shadow: var(--shadow-md);
  }

  .map-node.peer:active {
    transform: translate(calc(-50% + 1px), calc(-50% + 1px));
    box-shadow: none;
  }

  .map-node.hub {
    background: var(--panel-warm);
    cursor: default;
  }

  .map-node.cursor-here {
    border-width: 2px;
    box-shadow: 0 0 0 2.5px var(--honey), 5px 5px 0 var(--ink-shadow);
  }

  .map-node.paused {
    opacity: 0.68;
  }

  .node-icon {
    width: 32px;
    height: 32px;
    border-radius: 9px;
    border: 1.5px solid var(--line);
    background: var(--panel-warm);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .node-icon.honey-bg {
    background: var(--honey);
    color: #16120f;
  }

  .node-meta {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .node-title {
    font-weight: 800;
    font-size: 12.5px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .node-chips {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-wrap: wrap;
  }

  .mini-chip {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 700;
    background: var(--cloud-warm);
    border: 1px solid var(--line-soft);
    color: var(--text);
  }

  .mini-chip.ok {
    background: var(--ok-bg);
    border-color: var(--ok);
    color: var(--ok);
  }

  .mini-chip.honey {
    background: var(--honey);
    border-color: var(--line);
    color: #16120f;
  }

  .map-empty {
    position: relative;
    z-index: 2;
    min-height: 225px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 16px;
    text-align: center;
  }

  .map-empty p {
    margin: 0;
    max-width: 380px;
    font-weight: 600;
    font-size: 13px;
  }
</style>
