<script lang="ts">
  import { models } from '../../../../../src-tauri/src/converter/models/muscriptor-manifest.json';
  import { t } from '../../i18n';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import SettingReveal from '../Settings/SettingReveal.svelte';
  import { modelSize } from './presentation';

  let expanded = $state(false);
  const panelId = $props.id();

  type Specs = {
    cores: number | string;
    ram: number | string;
    gpu: 'optional' | 'integrated' | number | `${number}+`;
  };
  const estimates: Record<string, [minimum: Specs, recommended: Specs]> = {
    small: [
      { cores: 2, ram: 4, gpu: 'optional' },
      { cores: 4, ram: 8, gpu: 'integrated' },
    ],
    medium: [
      { cores: 4, ram: 8, gpu: 'optional' },
      { cores: 6, ram: 16, gpu: 4 },
    ],
    large: [
      { cores: 4, ram: 16, gpu: 6 },
      { cores: '6–8', ram: '16–32', gpu: '8+' },
    ],
  };
</script>

<div class="requirements">
  <button type="button" aria-controls={panelId} aria-expanded={expanded} onclick={() => expanded = !expanded}>
    {t('converter.modelRequirements')}
    <span class="chevron" aria-hidden="true"><FluentIcon name="ChevronDown" size={14} /></span>
  </button>
  <div id={panelId}>
    <SettingReveal open={expanded}>
      <div class="details">
        <table aria-label={t('converter.modelRequirements')}>
          <thead>
            <tr>
              <th scope="col">{t('converter.hostModel')}</th>
              <th scope="col">{t('converter.minimum')}</th>
              <th scope="col">{t('converter.recommended')}</th>
            </tr>
          </thead>
          <tbody>
            {#each models as model (model.id)}
              {#if estimates[model.id]}
                <tr>
                  <th scope="row">{model.name}<span>{modelSize(model.bytes)}</span></th>
                  {#each estimates[model.id] as { cores, ram, gpu }}
                    <td>
                      {t('converter.coresAndMemory', { cores, ram })}
                      <span>{gpu === 'optional' ? t('converter.gpuOptional') : gpu === 'integrated'
                        ? t('converter.integratedGpu') : t('converter.videoMemory', { gb: gpu })}</span>
                    </td>
                  {/each}
                </tr>
              {/if}
            {/each}
          </tbody>
        </table>
        <p>{t('converter.modelRequirementsHint')}</p>
      </div>
    </SettingReveal>
  </div>
</div>

<style>
  .requirements {
    flex: none;
    margin-top: 12px;
    border-radius: var(--radius-md);
    background: var(--control-fill);
  }
  button {
    display: flex;
    width: 100%;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 10px 12px;
    border: none;
    border-radius: inherit;
    background: transparent;
    color: var(--text-primary);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
  }
  button:hover { background: var(--control-fill-hover); }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  .chevron { display: inline-flex; color: var(--text-secondary); transition: transform var(--transition-fast); }
  [aria-expanded="true"] .chevron { transform: rotate(180deg); }
  @media (prefers-reduced-motion: reduce) { .chevron { transition: none; } }

  .details { padding: 0 12px 12px; font-size: 12px; line-height: 1.45; }
  table { width: 100%; border-collapse: collapse; text-align: left; font-variant-numeric: tabular-nums; }
  th, td { padding: 7px 0; vertical-align: top; }
  th { font-weight: 600; }
  th + th, td { padding-left: 10px; }
  thead th { padding-top: 0; color: var(--text-secondary); }
  tbody tr { border-top: 1px solid var(--border-subtle); }
  tbody span { display: block; font-weight: 400; color: var(--text-secondary); }
  p { margin: 4px 0 0; color: var(--text-secondary); }

  @media (max-height: 610px) {
    .requirements { margin-top: 8px; }
    button { padding-block: 7px; }
    .details { padding-bottom: 8px; line-height: 1.3; }
    th, td { padding-block: 4px; }
    p { margin-top: 2px; }
  }
</style>
