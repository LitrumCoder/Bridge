<script lang="ts">
  import { settings } from '../lib/settings.svelte';
  import Icon from './Icon.svelte';

  type Section = 'devices' | 'layout' | 'files' | 'midi' | 'network' | 'logs' | 'settings';

  interface Props {
    onNavigate: (section: Section) => void;
    onShowCode: () => void;
  }

  let { onNavigate, onShowCode }: Props = $props();
  const t = $derived(settings.t);
</script>

{#if !settings.wizardDismissed}
  <section class="card wizard" data-testid="onboarding-wizard">
    <div class="row wizard-head">
      <span class="wizard-badge">
        <Icon name="wizard" size={16} />
      </span>
      <div>
        <div class="wizard-title">{t.wizard.title}</div>
        <div class="muted wizard-sub">{t.wizard.subtitle}</div>
      </div>
      <span class="spacer"></span>
      <button
        type="button"
        class="sm"
        data-testid="hide-wizard"
        onclick={() => settings.setWizardDismissed(true)}
      >
        {t.wizard.hide}
      </button>
    </div>

    <div class="steps">
      <div class="step-card">
        <div class="step-head">
          <span class="step-num">1</span>
          <strong>{t.wizard.step1Title}</strong>
        </div>
        <p class="muted step-body">{t.wizard.step1Body}</p>
        <button type="button" class="sm" onclick={() => onNavigate('network')}>
          <Icon name="doctor" size={14} />
          {t.wizard.step1Action}
        </button>
      </div>

      <div class="step-card">
        <div class="step-head">
          <span class="step-num">2</span>
          <strong>{t.wizard.step2Title}</strong>
        </div>
        <p class="muted step-body">{t.wizard.step2Body}</p>
        <button type="button" class="sm primary" onclick={onShowCode}>
          <Icon name="qr" size={14} />
          {t.wizard.step2Action}
        </button>
      </div>

      <div class="step-card">
        <div class="step-head">
          <span class="step-num">3</span>
          <strong>{t.wizard.step3Title}</strong>
        </div>
        <p class="muted step-body">{t.wizard.step3Body}</p>
        <button type="button" class="sm" onclick={() => onNavigate('layout')}>
          <Icon name="layout" size={14} />
          {t.wizard.step3Action}
        </button>
      </div>
    </div>
  </section>
{/if}

<style>
  .wizard {
    background: var(--panel-warm);
    border-style: solid;
  }

  .wizard-head {
    margin-bottom: 12px;
  }

  .wizard-badge {
    width: 34px;
    height: 34px;
    border-radius: 10px;
    background: var(--honey);
    color: #16120f;
    border: 1.5px solid var(--line);
    box-shadow: var(--shadow-sm);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .wizard-title {
    font-weight: 800;
    font-size: 15px;
  }

  .wizard-sub {
    font-size: 12.5px;
  }

  .steps {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(210px, 1fr));
    gap: 10px;
  }

  .step-card {
    background: var(--panel);
    border: 1.5px solid var(--line);
    border-radius: 12px;
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .step-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .step-num {
    width: 22px;
    height: 22px;
    border-radius: 999px;
    background: var(--sky);
    color: var(--text);
    border: 1.5px solid var(--line);
    font-size: 12px;
    font-weight: 800;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .step-body {
    margin: 0;
    font-size: 12.5px;
    flex: 1;
  }
</style>
