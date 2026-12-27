<script lang="ts">
  import Hint from '../components/Hint.svelte';
  import Icon from '../components/Icon.svelte';
  import SkyArt from '../components/SkyArt.svelte';
  import { base32 } from '../lib/base32';
  import { daemon } from '../lib/daemon.svelte';
  import { settings } from '../lib/settings.svelte';

  const t = $derived(settings.t);

  function saveJitter(bufferMs: number, adaptive: boolean) {
    const s = daemon.daemonSettings;
    if (!s) return;
    const clamped = Math.max(0, Math.min(20, Math.round(bufferMs)));
    void daemon.run({ UpdateSettings: { ...s, midi_buffer_ms: clamped, midi_adaptive: adaptive } });
  }

  function togglePort(portName: string) {
    const s = daemon.daemonSettings;
    if (!s) return;
    const allNames = daemon.midiPorts.map((p) => p.name);
    const current = s.midi_allowed_ports.length === 0 ? allNames : s.midi_allowed_ports;
    const next = current.includes(portName)
      ? current.filter((n) => n !== portName)
      : [...current, portName];
    const midi_allowed_ports = next.length === allNames.length ? [] : next;
    void daemon.run({ UpdateSettings: { ...s, midi_allowed_ports } });
  }
</script>

<h1>
  <Icon name="midi" size={23} />
  {t.midi.title}
</h1>

{#if daemon.caps?.os === 'windows'}
  <div class="card warm" data-testid="loopmidi-hint">
    <div class="row">
      <Icon name="info" size={16} />
      <strong>{t.midi.loopMidiTitle}</strong>
      <Hint term="loopMidi" />
    </div>
    <p class="muted" style="margin:6px 0 0;font-size:13px">{t.midi.loopMidiHint}</p>
  </div>
{/if}

{#if daemon.daemonSettings}
  {@const cfg = daemon.daemonSettings}
  <div class="card row" data-testid="midi-jitter">
    <label class="jitter-label">
      <strong>{t.midi.jitterBuffer}:</strong>
      <span class="pill honey mono">{cfg.midi_buffer_ms} {t.common.msUnit}</span>
      <input
        type="range"
        class="jitter-slider"
        min="0"
        max="20"
        value={cfg.midi_buffer_ms}
        onchange={(e) => saveJitter(Number((e.currentTarget as HTMLInputElement).value), cfg.midi_adaptive)}
        aria-label={t.midi.jitterBuffer}
      />
    </label>
    <span class="spacer"></span>
    <label class="adaptive-check">
      <input
        type="checkbox"
        checked={cfg.midi_adaptive}
        onchange={(e) => saveJitter(cfg.midi_buffer_ms, (e.currentTarget as HTMLInputElement).checked)}
      />
      <span>{t.midi.adaptive}</span>
    </label>
  </div>
{/if}

<h2>{t.midi.localPorts}</h2>
{#if daemon.midiPorts.length === 0}
  <p class="muted">{t.midi.noLocalPorts}</p>
{:else}
  <div class="card col">
    {#each daemon.midiPorts as p (p.name + p.is_input)}
      <label class="port-row">
        <input type="checkbox" checked={p.shared} onchange={() => togglePort(p.name)} />
        <strong class="mono">{p.name}</strong>
        <span class="pill soft">{p.is_input ? t.midi.inputPort : t.midi.outputPort}</span>
      </label>
    {/each}
  </div>
{/if}

<h2>{t.midi.streamsTitle}</h2>
{#if daemon.midi.length === 0}
  <div class="empty-card">
    <SkyArt variant="empty-cloud" width={136} />
    <p class="muted" style="margin:0">{t.midi.none}</p>
  </div>
{:else}
  <div class="card" style="padding:0;overflow:hidden">
    <table>
      <thead>
        <tr>
          <th>{t.midi.port}</th>
          <th>{t.midi.direction}</th>
          <th>{t.midi.events}</th>
          <th>{t.midi.late}</th>
          <th>{t.midi.latency}</th>
        </tr>
      </thead>
      <tbody>
        {#each daemon.midi as m (base32(m.device) + m.port + m.to_instrument)}
          <tr>
            <td><strong>{daemon.nameOf(m.device)}</strong> <span class="mono muted">#{m.port}</span></td>
            <td class="muted">{m.to_instrument ? t.midi.toInstrument : t.midi.fromInstrument}</td>
            <td class="mono">{m.events}</td>
            <td class="mono">
              {m.late}
              <span class="muted">({m.events > 0 ? ((m.late / m.events) * 100).toFixed(1) : '0.0'}%)</span>
            </td>
            <td class="mono"><strong>{((m.min_transit_us + m.buffer_us) / 1000).toFixed(1)} {t.common.msUnit}</strong></td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}

<style>
  .jitter-label {
    gap: 10px;
  }

  .jitter-slider {
    width: 200px;
  }

  .adaptive-check {
    padding: 5px 10px;
    border-radius: 9px;
    background: var(--panel-warm);
    border: 1px solid var(--line-soft);
    font-weight: 600;
  }

  .port-row {
    padding: 6px 8px;
    border-radius: 8px;
    background: var(--panel-warm);
    border: 1px solid var(--line-soft);
    cursor: pointer;
  }
</style>
