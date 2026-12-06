<script lang="ts">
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

<h1>{t.midi.title}</h1>

{#if daemon.caps?.os === 'windows'}
  <div class="card" data-testid="loopmidi-hint">
    <strong>{t.midi.loopMidiTitle}</strong>
    <p class="muted" style="margin:6px 0 0">{t.midi.loopMidiHint}</p>
  </div>
{/if}

{#if daemon.daemonSettings}
  {@const cfg = daemon.daemonSettings}
  <div class="card row" data-testid="midi-jitter">
    <label>
      <strong>{t.midi.jitterBuffer}:</strong> {cfg.midi_buffer_ms} ms
      <input
        type="range"
        min="0"
        max="20"
        value={cfg.midi_buffer_ms}
        onchange={(e) => saveJitter(Number((e.currentTarget as HTMLInputElement).value), cfg.midi_adaptive)}
        aria-label={t.midi.jitterBuffer}
      />
    </label>
    <label>
      <input
        type="checkbox"
        checked={cfg.midi_adaptive}
        onchange={(e) => saveJitter(cfg.midi_buffer_ms, (e.currentTarget as HTMLInputElement).checked)}
      />
      {t.midi.adaptive}
    </label>
  </div>
{/if}

<h2>{t.midi.localPorts}</h2>
{#if daemon.midiPorts.length === 0}
  <p class="muted">{t.midi.noLocalPorts}</p>
{:else}
  <div class="card">
    {#each daemon.midiPorts as p (p.name + p.is_input)}
      <label class="row" style="padding:4px 0">
        <input type="checkbox" checked={p.shared} onchange={() => togglePort(p.name)} />
        <span>{p.name}</span>
        <span class="muted">({p.is_input ? t.midi.inputPort : t.midi.outputPort})</span>
      </label>
    {/each}
  </div>
{/if}

<h2>{t.midi.title}</h2>
{#if daemon.midi.length === 0}
  <p class="muted">{t.midi.none}</p>
{:else}
  <table>
    <thead>
      <tr><th>{t.midi.port}</th><th></th><th>{t.midi.events}</th><th>{t.midi.late}</th><th>{t.midi.latency}</th></tr>
    </thead>
    <tbody>
      {#each daemon.midi as m (base32(m.device) + m.port + m.to_instrument)}
        <tr>
          <td>{daemon.nameOf(m.device)} #{m.port}</td>
          <td class="muted">{m.to_instrument ? t.midi.toInstrument : t.midi.fromInstrument}</td>
          <td>{m.events}</td>
          <td>{m.late} ({m.events > 0 ? ((m.late / m.events) * 100).toFixed(1) : '0.0'}%)</td>
          <td>{((m.min_transit_us + m.buffer_us) / 1000).toFixed(1)} ms</td>
        </tr>
      {/each}
    </tbody>
  </table>
{/if}
