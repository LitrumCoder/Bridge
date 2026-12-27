<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import SkyArt from '../components/SkyArt.svelte';
  import { base32, sameId } from '../lib/base32';
  import { daemon } from '../lib/daemon.svelte';
  import { bounds, devices, labelScreen, moveDevice, snap } from '../lib/layout';
  import { settings } from '../lib/settings.svelte';
  import type { DeviceId, ScreenPlacement } from '../lib/types';

  const t = $derived(settings.t);
  let draft = $state<ScreenPlacement[]>([]);
  let dirty = $state(false);
  let saved = $state(false);
  let seen = -1;
  let selectedKey = $state<string | null>(null);
  let widthMm = $state(0);
  let heightMm = $state(0);
  let svg: SVGSVGElement | undefined = $state();
  let drag: {
    device: DeviceId;
    start: { x: number; y: number };
    clientStart: { x: number; y: number };
    base: ScreenPlacement[];
    moved: boolean;
  } | null = null;

  $effect(() => {
    const l = daemon.status?.layout;
    if (l && l.version.counter !== seen && !dirty && !drag) {
      seen = l.version.counter;
      draft = l.screens.map((s) => ({ ...s, rect_mm: { ...s.rect_mm } }));
    }
  });

  const box = $derived.by(() => {
    const b = bounds(draft.map((s) => s.rect_mm));
    const m = Math.max(b.w, b.h) * 0.1 + 26;
    return { x: b.x - m, y: b.y - m, w: b.w + 2 * m, h: b.h + 2 * m };
  });

  function screenKey(s: ScreenPlacement) {
    return `${base32(s.device)}:${s.screen}`;
  }

  function selectScreen(s: ScreenPlacement) {
    selectedKey = screenKey(s);
    widthMm = Math.round(s.rect_mm.w);
    heightMm = Math.round(s.rect_mm.h);
  }

  function applySize() {
    if (!selectedKey || widthMm < 20 || heightMm < 20) return;
    draft = draft.map((s) =>
      screenKey(s) === selectedKey
        ? { ...s, rect_mm: { ...s.rect_mm, w: widthMm, h: heightMm } }
        : s,
    );
    dirty = true;
    saved = false;
  }

  function swapOrientation() {
    if (!selectedKey || widthMm < 20 || heightMm < 20) return;
    const nextW = heightMm;
    const nextH = widthMm;
    widthMm = nextW;
    heightMm = nextH;
    applySize();
  }

  function point(e: PointerEvent) {
    const ctm = svg?.getScreenCTM();
    if (!svg || !ctm) return { x: 0, y: 0 };
    const p = new DOMPoint(e.clientX, e.clientY).matrixTransform(ctm.inverse());
    return { x: p.x, y: p.y };
  }

  function down(e: PointerEvent, device: DeviceId) {
    (e.currentTarget as Element).setPointerCapture?.(e.pointerId);
    drag = {
      device,
      start: point(e),
      clientStart: { x: e.clientX, y: e.clientY },
      base: draft,
      moved: false,
    };
  }

  function move(e: PointerEvent) {
    if (!drag) return;
    if (!drag.moved) {
      const dist = Math.hypot(e.clientX - drag.clientStart.x, e.clientY - drag.clientStart.y);
      if (dist <= 3) return;
      drag.moved = true;
    }
    const p = point(e);
    draft = moveDevice(drag.base, drag.device, p.x - drag.start.x, p.y - drag.start.y);
  }

  function up() {
    if (!drag) return;
    const didMove = drag.moved;
    const movedDevice = drag.device;
    drag = null;
    if (!didMove) return;
    draft = snap(draft, movedDevice);
    dirty = true;
    saved = false;
  }

  async function save() {
    if (await daemon.run({ SetLayout: { screens: draft } })) {
      dirty = false;
      saved = true;
    }
  }

  function isPausedOrLeft(d: DeviceId): boolean {
    if (me && sameId(d, me)) {
      return daemon.status?.state !== 'Connected';
    }
    const peer = daemon.status?.peers.find((p) => sameId(p.id, d));
    return !peer || peer.state !== 'Connected';
  }

  const me = $derived(daemon.status?.device_id);
  const sourceOnly = $derived(daemon.caps != null && daemon.caps.input_capture && !daemon.caps.input_inject);
</script>

<h1>
  <Icon name="layout" size={23} />
  {t.layout.title}
</h1>
<p class="muted" style="margin-top:-6px">{t.layout.hint}</p>

{#if draft.length === 0}
  <div class="empty-card">
    <SkyArt variant="empty-cloud" width={150} />
    <p class="muted" style="margin:0">{t.layout.empty}</p>
  </div>
{:else}
  <div class="canvas-frame">
    <svg
      bind:this={svg}
      viewBox="{box.x} {box.y} {box.w} {box.h}"
      class="editor"
      role="application"
      onpointermove={move}
      onpointerup={up}
    >
      <!-- Subtle decorative cloud puffs (paths only, never rect, keeping `svg.editor rect` purely for monitors) -->
      <g class="bg-clouds" opacity="0.42" pointer-events="none">
        <path
          d={`M ${box.x + box.w * 0.05} ${box.y + box.h * 0.16} Q ${box.x + box.w * 0.1} ${box.y + box.h * 0.07} ${box.x + box.w * 0.17} ${box.y + box.h * 0.14} Q ${box.x + box.w * 0.22} ${box.y + box.h * 0.14} ${box.x + box.w * 0.22} ${box.y + box.h * 0.19} L ${box.x + box.w * 0.04} ${box.y + box.h * 0.19} Z`}
          fill="var(--panel)"
        />
        <path
          d={`M ${box.x + box.w * 0.74} ${box.y + box.h * 0.84} Q ${box.x + box.w * 0.8} ${box.y + box.h * 0.74} ${box.x + box.w * 0.88} ${box.y + box.h * 0.81} Q ${box.x + box.w * 0.94} ${box.y + box.h * 0.81} ${box.x + box.w * 0.94} ${box.y + box.h * 0.87} L ${box.x + box.w * 0.73} ${box.y + box.h * 0.87} Z`}
          fill="var(--panel)"
        />
      </g>

      {#each devices(draft) as d (base32(d))}
        {@const myScreens = draft.filter((s) => sameId(s.device, d))}
        {@const anchorScreen = labelScreen(draft, d)}
        {@const scale = Math.max(box.w, box.h)}
        <g
          class="device"
          class:me={me && sameId(d, me)}
          class:paused={isPausedOrLeft(d)}
          data-device={base32(d)}
          role="button"
          tabindex="0"
          onpointerdown={(e) => down(e, d)}
        >
          {#each myScreens as s, idx (s.screen)}
            {@const resSize = Math.max(10, Math.min(scale / 46, s.rect_mm.w / 6.2, s.rect_mm.h / 4.2))}
            {@const dimSize = Math.max(8, Math.min(scale / 58, s.rect_mm.w / 7.8, s.rect_mm.h / 5.2))}
            <rect
              x={s.rect_mm.x}
              y={s.rect_mm.y}
              width={s.rect_mm.w}
              height={s.rect_mm.h}
              rx={Math.max(6, scale * 0.01)}
              role="button"
              tabindex="0"
              class:selected={selectedKey === screenKey(s)}
              onpointerdown={() => selectScreen(s)}
              onclick={() => selectScreen(s)}
              onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && selectScreen(s)}
            />
            {#if myScreens.length > 1}
              <text
                x={s.rect_mm.x + s.rect_mm.w - Math.max(10, resSize * 0.6)}
                y={s.rect_mm.y + Math.max(14, resSize * 0.9)}
                class="screen-idx"
                font-size={dimSize}
              >
                #{idx + 1}
              </text>
            {/if}
            <text
              x={s.rect_mm.x + s.rect_mm.w / 2}
              y={s.rect_mm.y + s.rect_mm.h * 0.56}
              class="res"
              font-size={resSize}
            >
              {s.px_width}×{s.px_height}
            </text>
            <text
              x={s.rect_mm.x + s.rect_mm.w / 2}
              y={s.rect_mm.y + s.rect_mm.h * 0.56 + resSize * 1.25}
              class="dims"
              font-size={dimSize}
            >
              {Math.round(s.rect_mm.w)}×{Math.round(s.rect_mm.h)} {t.common.mmUnit}
            </text>
          {/each}
          {#if anchorScreen}
            {@const nameSize = Math.max(11, Math.min(scale / 38, anchorScreen.rect_mm.w / 8.5, anchorScreen.rect_mm.h / 4.8))}
            <text
              x={anchorScreen.rect_mm.x + Math.max(10, nameSize * 0.65)}
              y={anchorScreen.rect_mm.y + Math.max(16, nameSize * 0.95)}
              class="name"
              font-size={nameSize}
            >
              {daemon.nameOf(d)}{me && sameId(d, me) && sourceOnly ? ` (${t.layout.sourceOnly})` : ''}
            </text>
          {/if}
        </g>
      {/each}
    </svg>
  </div>

  {#if selectedKey}
    <div class="card warm row" style="margin-top:12px" data-testid="screen-size-editor">
      <strong>{t.layout.selectedScreen}:</strong>
      <label>
        {t.layout.widthMm}
        <input type="number" min="20" max="5000" bind:value={widthMm} style="width:92px" />
      </label>
      <label>
        {t.layout.heightMm}
        <input type="number" min="20" max="5000" bind:value={heightMm} style="width:92px" />
      </label>
      <button type="button" onclick={applySize} data-testid="apply-screen-size">{t.layout.applySize}</button>
      <button type="button" onclick={swapOrientation} data-testid="swap-orientation">{t.layout.swapOrientation}</button>
    </div>
  {/if}

  <div class="row" style="margin-top:12px">
    <button type="button" class="primary" disabled={!dirty} onclick={save} data-testid="save-layout">
      <Icon name="check" size={15} />
      {t.common.save}
    </button>
    {#if saved}
      <span class="pill ok">{t.layout.saved}</span>
    {/if}
  </div>
{/if}

<style>
  .canvas-frame {
    padding: 8px;
    border-radius: 16px;
    border: 1.5px solid var(--line);
    background: var(--sky);
    box-shadow: var(--shadow-sm);
  }

  .editor {
    display: block;
    width: 100%;
    height: 420px;
    background: linear-gradient(180deg, var(--sky) 0%, var(--bg) 100%);
    border: 1.5px solid var(--line);
    border-radius: 11px;
    touch-action: none;
    user-select: none;
  }

  .device rect {
    fill: var(--screen);
    stroke: var(--line);
    stroke-width: 3;
    vector-effect: non-scaling-stroke;
    cursor: grab;
    transition: fill 120ms ease;
  }

  .device.me rect {
    fill: var(--screen-me);
  }

  .device.paused rect {
    fill: var(--screen-paused);
    opacity: 0.65;
    stroke-dasharray: 6 4;
  }

  .device:focus,
  .device rect:focus {
    outline: none;
  }

  .device:focus-visible,
  .device rect:focus-visible {
    outline: 2.5px solid var(--honey);
    outline-offset: 2px;
  }

  .device rect.selected {
    stroke: var(--amber);
    stroke-width: 4;
  }

  .device text {
    fill: var(--text);
    text-anchor: middle;
    dominant-baseline: middle;
    pointer-events: none;
  }

  .device text.name {
    text-anchor: start;
    font-weight: 800;
  }

  .device text.res {
    font-weight: 700;
    font-family: var(--font-mono);
  }

  .device text.dims {
    fill: var(--muted);
    font-family: var(--font-mono);
  }

  .device text.screen-idx {
    text-anchor: end;
    fill: var(--muted);
    font-weight: 700;
    font-family: var(--font-mono);
  }
</style>
