<script lang="ts">
  import type { LicenseInfo } from '$shared/licenses';

  let { entries, models, onselect }: {
    entries: LicenseInfo[];
    models: boolean;
    onselect: (license: LicenseInfo) => void;
  } = $props();
</script>

<div class={['licenses-grid', { 'model-grid': models }]}>
  {#each entries as lic (`${lic.name}@${lic.version}`)}
    <button type="button" class="license-chip" onclick={() => onselect(lic)}>
      <div class="chip-top">
        <span class="chip-name">{models ? lic.name.replace(/ model$/, '') : lic.name}</span>
        {#if !models && lic.version}
          <span class="chip-version">{lic.version}</span>
        {/if}
      </div>
      <div class="chip-bottom">
        <span class="chip-license">{lic.licenseName}</span>
        {#if models && lic.version}
          <span class="chip-version">· {lic.version}</span>
        {/if}
      </div>
    </button>
  {/each}
</div>

<style>
  .licenses-grid {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 12px;
    margin-top: 2px;
  }

  @media (max-width: 860px) {
    .licenses-grid {
      grid-template-columns: repeat(2, 1fr);
    }
  }

  @media (max-width: 480px) {
    .licenses-grid {
      grid-template-columns: 1fr;
    }
  }

  .license-chip {
    width: 100%;
    padding: 14px 18px;
    background: var(--control-fill, rgba(255, 255, 255, 0.05));
    border: none;
    border-radius: 4px;
    color: var(--text-primary);
    text-align: left;
    display: flex;
    flex-direction: column;
    gap: 4px;
    cursor: pointer;
    box-sizing: border-box;
    transition: background 0.16s ease;
  }

  .license-chip:hover {
    background: var(--bg-hover, rgba(255, 255, 255, 0.08));
  }

  .license-chip:active {
    background: rgba(255, 255, 255, 0.03);
  }

  .chip-top {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
  }

  .chip-name {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-primary);
    margin-right: 8px;
  }

  .chip-version {
    font-size: 13px;
    opacity: 0.65;
    color: var(--text-secondary);
  }

  .chip-bottom {
    display: flex;
    align-items: center;
  }

  .chip-license {
    font-size: 13px;
    opacity: 0.75;
    color: var(--text-secondary);
  }

  .model-grid {
    grid-template-columns: repeat(auto-fit, minmax(min(168px, 100%), 1fr));
  }

  .model-grid .license-chip { padding: 14px 16px; }
  .model-grid .chip-name { margin-right: 0; }
  .model-grid .chip-bottom { flex-wrap: wrap; gap: 4px; }
</style>
