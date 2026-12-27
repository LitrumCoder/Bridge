<script lang="ts">
  import { onMount } from 'svelte';

  import Hint from '../components/Hint.svelte';
  import Icon from '../components/Icon.svelte';
  import { daemon } from '../lib/daemon.svelte';
  import type { HintKey } from '../lib/i18n/ru';
  import { settings } from '../lib/settings.svelte';
  import type { NetworkProfileKind } from '../lib/types';

  const t = $derived(settings.t);
  let name = $state('');
  let autoJoin = $state(true);

  const mode = $derived(daemon.status?.state ?? 'Connected');
  const label = $derived(
    mode === 'Paused' ? t.common.paused : mode === 'Left' ? t.common.left : t.common.online,
  );

  const platformHintTerm = $derived.by<HintKey>(() => {
    const os = (daemon.diagnosis?.os ?? daemon.caps?.os ?? '').toLowerCase();
    if (os.includes('mac')) return 'accessibility';
    if (os.includes('linux')) return 'waylandPortal';
    return 'uipi';
  });

  onMount(() => {
    if (!daemon.diagnosis) {
      void daemon.runDiagnosis();
    }
  });

  function profileKindLabel(kind: NetworkProfileKind): string {
    switch (kind) {
      case 'Private':
        return t.network.profilePrivate;
      case 'Public':
        return t.network.profilePublic;
      case 'Domain':
        return t.network.profileDomain;
      default:
        return t.network.profileUnknown;
    }
  }

  function ifaceKindLabel(kind: string): string {
    switch (kind) {
      case 'physical_lan':
        return t.network.ifaceKindPhysical;
      case 'vpn':
        return t.network.ifaceKindVpn;
      case 'virtual':
        return t.network.ifaceKindVirtual;
      case 'link_local':
        return t.network.ifaceKindLinkLocal;
      case 'loopback':
        return t.network.ifaceKindLoopback;
      default:
        return kind;
    }
  }

  async function saveProfile() {
    if (await daemon.run({ SaveProfile: { name: name.trim(), auto_join: autoJoin } })) name = '';
  }
</script>

<h1>
  <Icon name="doctor" size={23} />
  {t.network.title}
</h1>

<!-- Device connection state -->
<div class="card">
  <div class="row">
    <strong>{t.network.state}:</strong>
    <span class="pill" class:ok={mode === 'Connected'} class:warn={mode === 'Paused'} data-testid="state">
      {label}
    </span>
    {#if daemon.status?.network_profile}
      <span class="pill soft">{daemon.status.network_profile}</span>
    {/if}
    <span class="spacer"></span>
    {#if mode === 'Connected'}
      <button type="button" onclick={() => daemon.run('Pause')}>
        <Icon name="pause" size={14} />
        {t.network.pause}
      </button>
      <button type="button" onclick={() => daemon.run('Leave')}>{t.network.leave}</button>
    {:else if mode === 'Paused'}
      <button type="button" class="primary" onclick={() => daemon.run('Resume')}>
        <Icon name="play" size={14} />
        {t.network.resume}
      </button>
      <button type="button" onclick={() => daemon.run('Leave')}>{t.network.leave}</button>
    {:else}
      <button type="button" class="primary" onclick={() => daemon.run('Rejoin')}>{t.network.rejoin}</button>
    {/if}
  </div>
  <p class="muted" style="margin:8px 0 0;font-size:12.5px">{t.network.pauseHint} {t.network.leaveHint}</p>
</div>

<!-- Network Doctor -->
<h2>
  <Icon name="shield" size={18} />
  {t.network.doctorTitle}
</h2>

<section class="card col" data-testid="network-doctor">
  <div class="row">
    <p class="muted" style="margin:0;flex:1">{t.network.doctorDesc}</p>
    <button
      type="button"
      disabled={daemon.diagnosing}
      data-testid="run-doctor"
      onclick={() => void daemon.runDiagnosis()}
    >
      <Icon name="refresh" size={15} />
      {daemon.diagnosing ? t.network.runningDoctor : t.network.runDoctor}
    </button>
    {#if daemon.diagnosis?.can_auto_repair_windows}
      <button
        type="button"
        class="primary"
        disabled={daemon.repairing}
        data-testid="repair-windows"
        onclick={() => void daemon.runWindowsRepair()}
      >
        <Icon name="wrench" size={15} />
        {daemon.repairing ? t.network.repairing : t.network.repairWindows}
      </button>
    {/if}
  </div>

  {#if daemon.lastRepair}
    <div class="card" class:ok={daemon.lastRepair.ok} class:error={!daemon.lastRepair.ok} data-testid="repair-result" style="margin-bottom:0">
      <div class="row">
        <Icon name={daemon.lastRepair.ok ? 'check' : 'alert'} size={16} />
        <strong>{t.network.repairDone}: {daemon.lastRepair.message}</strong>
      </div>
      {#if daemon.lastRepair.actions_taken.length > 0}
        <ul class="repair-list">
          {#each daemon.lastRepair.actions_taken as act, i (i)}
            <li>{act}</li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}

  {#if daemon.diagnosis}
    {@const d = daemon.diagnosis}
    <div class="diag-grid">
      <div class="diag-tile">
        <span class="tile-label muted">{t.network.selectedLan}</span>
        <strong class="mono">{d.selected_lan_ip ?? '—'}</strong>
      </div>

      <div class="diag-tile">
        <span class="tile-label muted">
          {t.network.profileKind}
          <Hint term="networkProfile" />
        </span>
        <span class="pill" class:ok={d.network_profile === 'Private' || d.network_profile === 'Domain'} class:warn={d.network_profile === 'Public'}>
          {profileKindLabel(d.network_profile)}
        </span>
      </div>

      <div class="diag-tile">
        <span class="tile-label muted">{t.network.firewall}</span>
        <span
          class="pill"
          class:ok={d.firewall.udp_47800_allowed && d.firewall.udp_47801_allowed}
          class:warn={d.firewall.checked && (!d.firewall.udp_47800_allowed || !d.firewall.udp_47801_allowed)}
        >
          {d.firewall.udp_47800_allowed && d.firewall.udp_47801_allowed ? t.network.firewallOk : t.network.firewallBlocked}
        </span>
      </div>

      <div class="diag-tile">
        <span class="tile-label muted">{t.network.mdnsBeacon}</span>
        <span class="mono discovery-line">
          <span>mDNS {d.mdns_active ? '✓' : '×'}</span>
          <span class="udp-ports">UDP {d.quic_port}/{d.udp_beacon_port}</span>
        </span>
      </div>

      <div class="diag-tile">
        <span class="tile-label muted">
          {t.network.platformPerms}
          <Hint term={platformHintTerm} />
        </span>
        <span class="pill" class:ok={d.platform_permissions_ok} class:warn={!d.platform_permissions_ok}>
          {d.platform_permissions_ok ? 'OK' : '!'}
        </span>
      </div>
    </div>

    {#if d.platform_permission_detail}
      <div class="muted" style="font-size:12px">{d.platform_permission_detail}</div>
    {/if}

    <!-- Interfaces table -->
    {#if d.interfaces.length > 0}
      <div>
        <h3>{t.network.interfacesTitle}</h3>
        <div class="table-wrap" data-testid="doctor-interfaces">
          <table>
            <thead>
              <tr>
                <th>{t.network.ifaceName}</th>
                <th>{t.network.ifaceIp}</th>
                <th>{t.network.ifaceKind}</th>
                <th>{t.network.ifaceStatus}</th>
              </tr>
            </thead>
            <tbody>
              {#each d.interfaces as iface (iface.name + iface.ip)}
                <tr class:selected-row={iface.selected} class:vpn-row={iface.kind === 'vpn'}>
                  <td>
                    <strong>{iface.name}</strong>
                    {#if iface.selected}
                      <span class="pill honey" style="margin-left:6px">{t.network.ifaceSelected}</span>
                    {/if}
                    {#if iface.kind === 'vpn'}
                      <span class="pill warn" style="margin-left:6px">{t.network.ifaceVpn}</span>
                    {/if}
                  </td>
                  <td class="mono">{iface.ip}{iface.prefix_len != null ? `/${iface.prefix_len}` : ''}</td>
                  <td class="muted">{ifaceKindLabel(iface.kind)}</td>
                  <td>
                    <span class="dot" class:ok={iface.is_up}></span>
                    {iface.is_up ? 'UP' : 'DOWN'}
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      </div>
    {/if}

    <!-- Diagnostic issues -->
    <div data-testid="doctor-issues">
      <h3>{t.network.issuesTitle}</h3>
      {#if d.issues.length === 0}
        <div class="card ok row" style="margin-bottom:0">
          <Icon name="check" size={16} />
          <strong>{t.network.issuesNone}</strong>
        </div>
      {:else}
        <div class="col">
          {#each d.issues as issue (issue.code)}
            <div
              class="issue-card"
              class:issue-err={issue.severity === 'Error'}
              class:issue-warn={issue.severity === 'Warning'}
              data-testid="doctor-issue"
            >
              <div class="row">
                <Icon name={issue.severity === 'Info' ? 'info' : 'alert'} size={16} />
                <strong>{issue.title}</strong>
                {#if issue.auto_fixable}
                  <span class="pill honey">{t.network.autoFixable}</span>
                {/if}
              </div>
              <p class="issue-detail">{issue.detail}</p>
              {#if issue.recommendation}
                <p class="issue-rec">{issue.recommendation}</p>
              {/if}
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
</section>

<!-- Saved Network Profiles -->
<h2>
  <Icon name="network" size={17} />
  {t.network.profiles}
</h2>
{#each daemon.profiles as p (p.name)}
  <div class="card row">
    <strong>{p.name}</strong>
    {#if p.current}<span class="pill ok">{t.network.current}</span>{/if}
    {#if p.auto_join}<span class="muted">{t.network.autoJoin}</span>{/if}
    <span class="spacer"></span>
    <button type="button" class="sm" onclick={() => daemon.run({ ForgetProfile: { name: p.name } })}>
      {t.network.forget}
    </button>
  </div>
{:else}
  <p class="muted">{t.network.profilesNone}</p>
{/each}

<div class="card warm row">
  <input type="text" placeholder={t.network.profileName} bind:value={name} aria-label={t.network.profileName} style="flex:1;min-width:180px" />
  <label><input type="checkbox" bind:checked={autoJoin} /> {t.network.autoJoin}</label>
  <button type="button" class="primary" disabled={!name.trim()} onclick={saveProfile}>{t.common.save}</button>
</div>

<style>
  .diag-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(165px, 1fr));
    gap: 9px;
  }

  .diag-tile {
    background: var(--panel-warm);
    border: 1.5px solid var(--line-soft);
    border-radius: 10px;
    padding: 9px 11px;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 5px;
  }

  .tile-label {
    font-size: 11.5px;
    font-weight: 700;
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .discovery-line {
    font-size: 12.5px;
    display: flex;
    flex-wrap: wrap;
    gap: 4px 8px;
    align-items: center;
  }

  .udp-ports {
    white-space: nowrap;
  }

  .table-wrap {
    border: 1.5px solid var(--line);
    border-radius: 10px;
    overflow: hidden;
    background: var(--panel);
  }

  tr.selected-row {
    background: var(--panel-warm);
  }

  tr.vpn-row {
    background: var(--warn-bg);
  }

  .issue-card {
    padding: 11px 13px;
    border-radius: 10px;
    border: 1.5px solid var(--line);
    background: var(--panel-warm);
  }

  .issue-card.issue-warn {
    background: var(--warn-bg);
    border-color: var(--warn);
  }

  .issue-card.issue-err {
    background: var(--err-bg);
    border-color: var(--err);
  }

  .issue-detail {
    margin: 5px 0 3px;
    font-size: 13px;
  }

  .issue-rec {
    margin: 0;
    font-size: 12.5px;
    color: var(--muted);
    font-weight: 600;
  }

  .repair-list {
    margin: 6px 0 0;
    padding-left: 18px;
    font-size: 12.5px;
  }
</style>
