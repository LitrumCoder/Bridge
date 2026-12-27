<script lang="ts">
  import { open } from '@tauri-apps/plugin-dialog';

  import CloudMap from '../components/CloudMap.svelte';
  import Hint from '../components/Hint.svelte';
  import Icon from '../components/Icon.svelte';
  import OnboardingWizard from '../components/OnboardingWizard.svelte';
  import SkyArt from '../components/SkyArt.svelte';
  import { base32, fingerprint, sameId } from '../lib/base32';
  import { daemon } from '../lib/daemon.svelte';
  import { expect, qrSvg } from '../lib/ipc';
  import { settings } from '../lib/settings.svelte';
  import {
    type ControlCommandDto,
    type DeviceEntry,
    type PairTarget,
    type PeerStatus,
    PERMISSIONS,
  } from '../lib/types';
  import { updater } from '../lib/updater.svelte';
  import { isPeerOutdated, isValidHttpUrl, platformIcon, platformLabel } from '../lib/version';

  type Section = 'devices' | 'layout' | 'files' | 'midi' | 'network' | 'logs' | 'settings';

  interface Props {
    onNavigate?: (section: Section) => void;
  }

  let { onNavigate }: Props = $props();
  const t = $derived(settings.t);

  let invite = $state<{ code: string; qr: string; expires: number } | null>(null);
  let target = $state('');
  let code = $state('');
  let paired = $state<string | null>(null);

  // Per-device Fleet Control UI state
  let urlOpenFor = $state<string | null>(null);
  let urlInput = $state('');
  let urlError = $state<string | null>(null);
  let confirmDanger = $state<{ deviceKey: string; deviceName: string; cmd: 'LockScreen' | 'Sleep' | 'DisplayOff'; label: string } | null>(null);
  let volumeDraft = $state<Record<string, number>>({});

  const isUri = $derived(target.trim().startsWith('bridge://'));
  const canPair = $derived(
    target.trim().length > 0 && (isUri || code.replace(/\s/g, '').length === 6),
  );
  const outdatedPeers = $derived(updater.outdatedPeers(daemon.status?.peers ?? []));

  async function showCode() {
    const r = await daemon.run('OpenPairing');
    if (!r) return;
    const i = expect(r, 'PairingInvite');
    invite = { code: i.code, qr: await qrSvg(i.qr_uri).catch(() => ''), expires: i.expires_secs };
    document.getElementById('pair-card')?.scrollIntoView?.({ behavior: 'smooth', block: 'center' });
  }

  async function closeCode() {
    await daemon.run('ClosePairing');
    invite = null;
  }

  async function pair() {
    const raw = target.trim();
    let pairTarget: PairTarget;
    if (raw.startsWith('bridge://')) {
      pairTarget = { Uri: raw };
    } else if (/^[\d.]+:\d+$|^\[.*\]:\d+$/.test(raw)) {
      pairTarget = { Address: raw };
    } else {
      pairTarget = { Nearby: raw };
    }
    const r = await daemon.run({
      Pair: { target: pairTarget, code: isUri ? '' : code.replace(/\s/g, '') },
    });
    if (r) {
      paired = fingerprint(expect(r, 'Paired').device);
      code = '';
      target = '';
    }
  }

  function peerFor(d: DeviceEntry): PeerStatus | undefined {
    return daemon.status?.peers.find((p) => sameId(p.id, d.id));
  }

  function statusSummary(d: DeviceEntry, peer: PeerStatus | undefined) {
    if (!peer) return { text: t.common.offline, kind: 'offline' as const };
    if (peer.state === 'Paused') return { text: t.common.paused, kind: 'warn' as const };
    const rtt =
      peer.rtt_us != null
        ? `${t.common.online} · ${(peer.rtt_us / 1000).toFixed(1)} ${t.common.msUnit}`
        : t.common.online;
    return { text: rtt, kind: 'ok' as const };
  }

  function togglePerm(d: DeviceEntry, perm: number) {
    const granted = d.granted.includes(perm) ? d.granted.filter((g) => g !== perm) : [...d.granted, perm];
    void daemon.run({ SetPermissions: { device: base32(d.id), granted } });
  }

  function currentVolume(d: DeviceEntry, peer: PeerStatus | undefined): number {
    const k = base32(d.id);
    if (k in volumeDraft) return volumeDraft[k]!;
    return peer?.telemetry?.volume ?? 50;
  }

  async function commitVolume(d: DeviceEntry, val: number) {
    const clamped = Math.max(0, Math.min(100, Math.round(val)));
    const k = base32(d.id);
    volumeDraft = { ...volumeDraft, [k]: clamped };
    await daemon.sendControl(k, { SetVolume: clamped });
  }

  async function runControl(d: DeviceEntry, cmd: ControlCommandDto) {
    await daemon.sendControl(base32(d.id), cmd);
  }

  async function sendFileTo(d: DeviceEntry) {
    const picked = await open({ multiple: true, directory: false });
    const paths = picked == null ? [] : Array.isArray(picked) ? picked : [picked];
    if (paths.length > 0) {
      await daemon.run({ Send: { device: base32(d.id), paths } });
    }
  }

  function openUrlForm(deviceKey: string) {
    if (urlOpenFor === deviceKey) {
      urlOpenFor = null;
      urlError = null;
      return;
    }
    urlOpenFor = deviceKey;
    urlInput = '';
    urlError = null;
  }

  async function submitUrl(d: DeviceEntry) {
    const raw = urlInput.trim();
    if (!isValidHttpUrl(raw)) {
      urlError = t.devices.openUrlInvalid;
      return;
    }
    urlError = null;
    const res = await daemon.sendControl(base32(d.id), { OpenUrl: raw });
    if (res?.ok) {
      urlOpenFor = null;
      urlInput = '';
    }
  }

  function askDanger(d: DeviceEntry, cmd: 'LockScreen' | 'Sleep' | 'DisplayOff', label: string) {
    confirmDanger = {
      deviceKey: base32(d.id),
      deviceName: d.name ?? fingerprint(d.id),
      cmd,
      label,
    };
  }

  async function executeDanger() {
    if (!confirmDanger) return;
    const { deviceKey, cmd } = confirmDanger;
    confirmDanger = null;
    await daemon.sendControl(deviceKey, cmd);
  }

  function focusPeerFromMap(peer: PeerStatus) {
    const key = base32(peer.id);
    void daemon.run({ SwitchToDevice: { device: key } });
    document.getElementById(`device-${key}`)?.scrollIntoView?.({ behavior: 'smooth', block: 'nearest' });
  }

  const perms = [
    ['input', PERMISSIONS.input],
    ['files', PERMISSIONS.files],
    ['clipboard', PERMISSIONS.clipboard],
    ['midi', PERMISSIONS.midi],
    ['control', PERMISSIONS.control],
  ] as const;
</script>

<div class="page-head">
  <h1>
    <Icon name="bee" size={24} />
    {t.devices.title}
  </h1>
  <span class="spacer"></span>
  {#if settings.wizardDismissed}
    <button type="button" class="sm" data-testid="reopen-wizard" onclick={() => settings.setWizardDismissed(false)}>
      <Icon name="wizard" size={14} />
      {t.wizard.reopen}
    </button>
  {/if}
</div>

<OnboardingWizard
  onNavigate={(sec) => onNavigate?.(sec)}
  onShowCode={() => void showCode()}
/>

<!-- Incoming pairing confirmation cards with 8-char SAS -->
{#each daemon.pendingPairings as req (base32(req.device))}
  <div class="card accent-card pair-request" data-testid="incoming-pair">
    <div class="row">
      <span class="req-icon"><Icon name={platformIcon(req.platform)} size={20} /></span>
      <div>
        <div class="req-title">
          <strong>{t.devices.incomingTitle}: {req.name}</strong>
          <span class="pill soft">{platformLabel(req.platform)}</span>
        </div>
        <div class="muted req-sub">
          <span class="mono">{req.fingerprint}</span>
          {#if req.addr} · <span class="mono">{req.addr}</span>{/if}
        </div>
      </div>
      <span class="spacer"></span>
      <div class="sas-box">
        <span class="sas-label">{t.devices.sasLabel}</span>
        <span class="sas-code mono" data-testid="incoming-sas">{req.sas}</span>
      </div>
    </div>
    <div class="row" style="margin-top:10px">
      <span class="muted" style="font-size:12.5px">{t.devices.incomingHint}</span>
      <span class="spacer"></span>
      <button
        type="button"
        class="primary sm"
        data-testid="accept-pair"
        onclick={() => daemon.approvePairing(base32(req.device))}
      >
        <Icon name="check" size={14} />
        {t.devices.acceptPair}
      </button>
      <button
        type="button"
        class="sm"
        data-testid="decline-pair"
        onclick={() => daemon.rejectPairing(base32(req.device))}
      >
        <Icon name="x" size={14} />
        {t.devices.declinePair}
      </button>
    </div>
  </div>
{/each}

<!-- Outdated peer version notice -->
{#if outdatedPeers.length > 0}
  <div class="card warn row" data-testid="outdated-peers-banner">
    <Icon name="update" size={18} />
    <span>
      {t.updates.outdatedPeersBanner}
      <strong>{outdatedPeers.map((p) => `${p.name} (v${p.telemetry?.app_version || p.app_version})`).join(', ')}</strong>
    </span>
    <span class="spacer"></span>
    <button type="button" class="sm primary" onclick={() => updater.checkNow()}>
      {t.devices.checkUpdates}
    </button>
  </div>
{/if}

<!-- Interactive Sky Cloud Device Map -->
<CloudMap onFocusPeer={focusPeerFromMap} />

<!-- Paired devices command cards -->
{#if daemon.devices.length === 0}
  <div class="empty-card">
    <SkyArt variant="empty-cloud" width={150} />
    <p class="muted" style="margin:0">{t.devices.none}</p>
  </div>
{/if}

{#each daemon.devices as d (base32(d.id))}
  {@const key = base32(d.id)}
  {@const peer = peerFor(d)}
  {@const st = statusSummary(d, peer)}
  {@const tel = peer?.telemetry}
  {@const peerVersion = tel?.app_version || peer?.app_version || ''}
  {@const outdated = peer ? isPeerOutdated(peer, updater.version) : false}
  {@const hasControl = d.granted.includes(PERMISSIONS.control)}
  {@const macs = d.mac_addrs.length > 0 ? d.mac_addrs : (tel?.lan_macs ?? [])}
  {@const isCursorHere = daemon.cursor.kind === 'on' && sameId(daemon.cursor.device, d.id)}

  <article class="card device-card" class:cursor-active={isCursorHere} id={`device-${key}`} data-testid="device">
    <div class="row device-head">
      <span class="os-badge" class:online-badge={d.connected}>
        <Icon name={platformIcon(peer?.platform ?? 0)} size={19} />
      </span>
      <div class="device-title-wrap">
        <div class="row" style="gap:7px">
          <strong class="device-name">{d.name ?? fingerprint(d.id)}</strong>
          {#if isCursorHere}
            <span class="pill honey" data-testid="cursor-here-badge">
              <Icon name="bee" size={13} />
              {t.devices.cursorHereBadge}
            </span>
          {/if}
          <span class="pill" class:ok={st.kind === 'ok'} class:warn={st.kind === 'warn'}>
            <span class="dot" class:ok={st.kind === 'ok'} class:warn={st.kind === 'warn'}></span>
            {st.text}
          </span>
          {#if st.kind === 'ok'}
            <Hint term="rtt" />
          {/if}
          {#if outdated}
            <span class="pill warn" data-testid="outdated-badge">
              {t.devices.outdated}: v{peerVersion}
            </span>
          {/if}
        </div>
        <div class="row muted device-meta">
          <span class="mono">{fingerprint(d.id)}</span>
          <Hint term="fingerprint" />
          {#if peer}
            <span>· {platformLabel(peer.platform)}</span>
          {/if}
          {#if peerVersion}
            <span class="mono">· v{peerVersion}</span>
          {/if}
          {#if tel?.active_network}
            <span class="meta-item"><Icon name="wifi" size={13} /> {tel.active_network}</span>
          {/if}
          {#if tel?.battery_percent != null}
            <span class="meta-item" data-testid="peer-battery">
              <Icon name={tel.battery_charging ? 'battery-charging' : 'battery'} size={14} />
              {tel.battery_percent}%{tel.battery_charging ? ` (${t.devices.batteryCharging})` : ''}
            </span>
          {/if}
          {#if tel?.screen_locked}
            <span class="pill soft">
              <Icon name="lock" size={12} />
              {t.devices.lockedBadge}
            </span>
          {/if}
        </div>
      </div>

      <span class="spacer"></span>

      {#if outdated}
        <button type="button" class="sm" onclick={() => updater.checkNow()}>
          <Icon name="update" size={14} />
          {t.devices.checkUpdates}
        </button>
      {/if}
      <button type="button" class="sm" onclick={() => daemon.run({ Unpair: { device: key } })}>
        {t.devices.unpair}
      </button>
    </div>

    <!-- Fleet Control Dock for connected devices -->
    {#if d.connected && peer}
      <div class="fleet-dock" data-testid="fleet-dock">
        <!-- Audio & Media row -->
        <div class="fleet-row">
          {#if tel?.capabilities.volume !== false}
            <div class="vol-control">
              <button
                type="button"
                class="sm"
                aria-label={tel?.muted ? t.devices.unmute : t.devices.mute}
                title={tel?.muted ? t.devices.unmute : t.devices.mute}
                data-testid="mute-btn"
                onclick={() => runControl(d, { SetMute: !(tel?.muted ?? false) })}
              >
                <Icon name={tel?.muted ? 'volume-mute' : 'volume'} size={15} />
              </button>
              <input
                type="range"
                min="0"
                max="100"
                value={currentVolume(d, peer)}
                aria-label={`${t.devices.volume} ${d.name ?? fingerprint(d.id)}`}
                data-testid="volume-slider"
                oninput={(e) => {
                  volumeDraft = { ...volumeDraft, [key]: Number((e.currentTarget as HTMLInputElement).value) };
                }}
                onchange={(e) => void commitVolume(d, Number((e.currentTarget as HTMLInputElement).value))}
              />
              <span class="mono vol-val">{currentVolume(d, peer)}%</span>
            </div>
          {/if}

          {#if tel?.capabilities.media !== false}
            <div class="segmented" role="group" aria-label="Media controls">
              <button
                type="button"
                class="sm"
                title={t.devices.mediaPrev}
                aria-label={t.devices.mediaPrev}
                onclick={() => runControl(d, { Media: 'Prev' })}
              >
                <Icon name="prev" size={14} />
              </button>
              <button
                type="button"
                class="sm"
                title={t.devices.mediaPlayPause}
                aria-label={t.devices.mediaPlayPause}
                data-testid="media-play-pause"
                onclick={() => runControl(d, { Media: 'PlayPause' })}
              >
                <Icon name="play" size={14} />
              </button>
              <button
                type="button"
                class="sm"
                title={t.devices.mediaNext}
                aria-label={t.devices.mediaNext}
                onclick={() => runControl(d, { Media: 'Next' })}
              >
                <Icon name="next" size={14} />
              </button>
            </div>
          {/if}
        </div>

        <!-- Quick & Power actions row -->
        <div class="fleet-row">
          <button
            type="button"
            class="sm primary"
            data-testid="move-cursor-btn"
            onclick={() => daemon.run({ SwitchToDevice: { device: key } })}
          >
            <Icon name="cursor" size={14} />
            {t.devices.moveCursor}
          </button>
          <button type="button" class="sm" onclick={() => void sendFileTo(d)}>
            <Icon name="files" size={14} />
            {t.devices.sendFile}
          </button>
          {#if tel?.capabilities.open_url !== false}
            <button type="button" class="sm" data-testid="open-url-toggle" onclick={() => openUrlForm(key)}>
              <Icon name="link" size={14} />
              {t.devices.openUrl}
            </button>
          {/if}
          {#if tel?.capabilities.ping !== false}
            <button
              type="button"
              class="sm"
              data-testid="ping-btn"
              onclick={() => runControl(d, 'PingDevice')}
            >
              <Icon name="ping" size={14} />
              {t.devices.pingDevice}
            </button>
          {/if}

          <span class="spacer"></span>

          {#if tel?.capabilities.lock_screen !== false}
            <button
              type="button"
              class="sm"
              data-testid="lock-btn"
              onclick={() => askDanger(d, 'LockScreen', t.devices.lockScreen)}
            >
              <Icon name="lock" size={14} />
              {t.devices.lockScreen}
            </button>
          {/if}
          {#if tel?.capabilities.sleep !== false}
            <button
              type="button"
              class="sm"
              data-testid="sleep-btn"
              onclick={() => askDanger(d, 'Sleep', t.devices.sleep)}
            >
              <Icon name="sleep" size={14} />
              {t.devices.sleep}
            </button>
          {/if}
          {#if tel?.capabilities.display_off !== false}
            <button
              type="button"
              class="sm"
              data-testid="display-off-btn"
              onclick={() => askDanger(d, 'DisplayOff', t.devices.displayOff)}
            >
              <Icon name="display-off" size={14} />
              {t.devices.displayOff}
            </button>
          {/if}
        </div>

        <!-- Inline URL launcher -->
        {#if urlOpenFor === key}
          <form
            class="inline-panel row"
            data-testid="open-url-form"
            onsubmit={(e) => {
              e.preventDefault();
              void submitUrl(d);
            }}
          >
            <input
              type="url"
              placeholder={t.devices.openUrlPlaceholder}
              bind:value={urlInput}
              aria-label={t.devices.openUrl}
              style="flex:1;min-width:200px"
            />
            <button type="submit" class="sm primary">{t.devices.openUrlSend}</button>
            <button type="button" class="sm" onclick={() => (urlOpenFor = null)}>{t.common.cancel}</button>
            {#if urlError}
              <div class="error" style="width:100%;font-size:12px">{urlError}</div>
            {/if}
          </form>
        {/if}

        <!-- Dangerous action confirmation bar -->
        {#if confirmDanger?.deviceKey === key}
          <div class="inline-panel danger-confirm row" data-testid="danger-confirm">
            <Icon name="alert" size={16} />
            <strong>
              {t.devices.confirmDanger
                .replace('{action}', confirmDanger.label)
                .replace('{device}', confirmDanger.deviceName)}
            </strong>
            <span class="spacer"></span>
            <button type="button" class="sm danger" data-testid="confirm-danger-btn" onclick={() => void executeDanger()}>
              {t.common.confirm}
            </button>
            <button type="button" class="sm" onclick={() => (confirmDanger = null)}>
              {t.common.cancel}
            </button>
          </div>
        {/if}

        {#if !hasControl}
          <div class="muted" style="font-size:12px">{t.devices.controlDenied}</div>
        {/if}
      </div>
    {:else if !d.connected && macs.length > 0}
      <!-- Wake-on-LAN action for offline devices with known MAC -->
      <div class="fleet-dock wol-bar row">
        <Icon name="wol" size={16} />
        <span class="mono muted" style="font-size:12px">{macs.join(', ')}</span>
        <Hint term="wol" />
        <span class="spacer"></span>
        <button type="button" class="sm primary" data-testid="wol-btn" onclick={() => void daemon.wakePeer(key)}>
          <Icon name="wol" size={14} />
          {t.devices.wakeWol}
        </button>
      </div>
    {/if}

    <!-- All 5 permissions -->
    <div class="perms-row row">
      <span class="perms-label muted">
        {t.devices.permissions}:
        <Hint term="permissions" />
      </span>
      {#each perms as [permKey, id] (permKey)}
        <label class="perm-check">
          <input type="checkbox" checked={d.granted.includes(id)} onchange={() => togglePerm(d, id)} />
          <span>{t.devices[permKey]}</span>
        </label>
      {/each}
    </div>
  </article>
{/each}

<h2>
  <Icon name="wifi" size={17} />
  {t.devices.nearby}
</h2>
{#each daemon.nearby.filter((n) => !n.paired) as n (base32(n.id))}
  <div class="card row">
    <strong>{n.name ?? fingerprint(n.id)}</strong>
    <span class="muted mono">{fingerprint(n.id)} · {n.addrs[0] ?? ''}</span>
    <span class="spacer"></span>
    <button type="button" class="sm primary" onclick={() => (target = fingerprint(n.id))}>
      {t.devices.pairWith}
    </button>
  </div>
{:else}
  <p class="muted">{t.devices.nearbyNone}</p>
{/each}

<h2>
  <Icon name="qr" size={17} />
  {t.devices.pairSection}
</h2>
<div class="card" id="pair-card">
  <div class="row">
    <input
      type="text"
      placeholder={t.devices.pairTarget}
      bind:value={target}
      aria-label={t.devices.pairTarget}
      style="flex:1;min-width:220px"
    />
    {#if !isUri}
      <input type="text" placeholder="000 000" bind:value={code} size="8" aria-label={t.devices.pairCode} />
    {/if}
    <button type="button" class="primary" disabled={!canPair} onclick={pair}>{t.devices.pairWith}</button>
    {#if paired}
      <span class="pill ok">{t.devices.pairDone}: <span class="mono">{paired}</span></span>
    {/if}
  </div>
  <div class="row" style="margin-top:10px">
    <button type="button" onclick={showCode} data-testid="show-code">
      <Icon name="qr" size={15} />
      {t.devices.pairShow}
    </button>
    {#if invite}
      <button type="button" onclick={closeCode} data-testid="close-code">{t.devices.pairClose}</button>
    {/if}
  </div>
  {#if invite}
    <div class="pair-invite row">
      {#if invite.qr}<div class="qr">{@html invite.qr}</div>{/if}
      <div class="col">
        <div class="muted">{t.devices.pairCode}</div>
        <div class="code mono" data-testid="pair-code">{invite.code.slice(0, 3)} {invite.code.slice(3)}</div>
        <div class="muted" style="max-width:360px">{t.devices.pairHint}</div>
      </div>
    </div>
  {/if}
</div>

<style>
  .pair-request {
    background: var(--panel-warm);
  }

  .req-icon {
    width: 38px;
    height: 38px;
    border-radius: 10px;
    background: var(--honey);
    color: #16120f;
    border: 1.5px solid var(--line);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .req-title {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .req-sub {
    font-size: 12px;
    margin-top: 2px;
  }

  .sas-box {
    display: flex;
    flex-direction: column;
    align-items: center;
    background: var(--panel);
    border: 1.5px solid var(--line);
    border-radius: 10px;
    padding: 6px 12px;
    box-shadow: var(--shadow-sm);
  }

  .sas-label {
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--muted);
    font-weight: 700;
  }

  .sas-code {
    font-size: 18px;
    font-weight: 900;
    letter-spacing: 0.08em;
  }

  .device-card.cursor-active {
    border-width: 2px;
    box-shadow: 0 0 0 2.5px var(--honey), 5px 5px 0 var(--ink-shadow);
  }

  .os-badge {
    width: 38px;
    height: 38px;
    border-radius: 11px;
    border: 1.5px solid var(--line);
    background: var(--cloud-warm);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .os-badge.online-badge {
    background: var(--sky);
  }

  .device-title-wrap {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .device-name {
    font-size: 16px;
    font-weight: 800;
  }

  .device-meta {
    font-size: 12px;
    gap: 6px;
  }

  .meta-item {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .fleet-dock {
    margin-top: 12px;
    padding: 10px 12px;
    border-radius: 11px;
    background: var(--panel-warm);
    border: 1.5px solid var(--line-soft);
    display: flex;
    flex-direction: column;
    gap: 9px;
  }

  .wol-bar {
    flex-direction: row;
  }

  .fleet-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .vol-control {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 34px;
    padding: 0 10px 0 4px;
    border-radius: 9px;
    background: var(--panel);
    border: 1.5px solid var(--line);
  }

  .vol-control > button,
  .vol-control > button:hover:not(:disabled),
  .vol-control > button:active:not(:disabled) {
    height: 26px;
    padding: 0 7px;
    box-shadow: none;
    transform: none;
  }

  .fleet-row .segmented {
    height: 34px;
  }

  .fleet-row .segmented button {
    height: 100%;
    padding: 0 10px;
  }

  .vol-control input[type='range'] {
    width: 110px;
  }

  .vol-val {
    font-size: 12px;
    font-weight: 700;
    min-width: 34px;
    text-align: right;
  }

  .inline-panel {
    padding: 8px 10px;
    border-radius: 9px;
    background: var(--panel);
    border: 1.5px solid var(--line);
  }

  .danger-confirm {
    background: var(--err-bg);
    border-color: var(--err);
  }

  .perms-row {
    margin-top: 10px;
    padding-top: 10px;
    border-top: 1px solid var(--line-soft);
    font-size: 12.5px;
  }

  .perms-label {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-weight: 700;
  }

  .perm-check {
    padding: 3px 8px;
    border-radius: 8px;
    background: var(--panel-warm);
    border: 1px solid var(--line-soft);
    cursor: pointer;
    font-weight: 600;
  }

  .pair-invite {
    margin-top: 12px;
    padding: 12px;
    border-radius: 12px;
    background: var(--panel-warm);
    border: 1.5px solid var(--line);
  }

  .code {
    font-size: 30px;
    font-weight: 900;
    letter-spacing: 3px;
  }

  .qr :global(svg) {
    width: 140px;
    height: 140px;
    background: #fffdf5;
    border: 1.5px solid #16120f;
    border-radius: 10px;
    padding: 6px;
  }
</style>
