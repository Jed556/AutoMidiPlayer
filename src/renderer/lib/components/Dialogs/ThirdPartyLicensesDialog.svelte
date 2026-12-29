<script lang="ts">
  import LicenseGrid from '../About/LicenseGrid.svelte';
  import { api } from '../../backend';
  import { groupLicenses, linkedModelLicenses } from '$shared/licenses';
  import { onMount } from 'svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import { loadOpenSourceLicenses, type LicenseInfo } from '../../data/aboutData';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import Button from '../Common/Button.svelte';
  import InlineLink from '../Common/InlineLink.svelte';
  import ContentDialog from './ContentDialog.svelte';
  import { t } from '../../i18n';

  let licenses = $state<LicenseInfo[]>([]);
  let primaryLicenses = $state<LicenseInfo[]>([]);
  let showAll = $state(uiStore.dialogData?.showAll === true);
  let visibleLicenses = $derived(showAll ? licenses : primaryLicenses);
  onMount(() => {
    void Promise.all([loadOpenSourceLicenses(), loadOpenSourceLicenses(true),
      api.converter.localModels().catch(() => [])]).then(([primary, all, local]) => {
      const linked = linkedModelLicenses(local);
      primaryLicenses = [...primary, ...linked];
      licenses = [...all, ...linked];
    });
  });

  let currentLicense = $derived.by<LicenseInfo | null>(() => {
    const data = uiStore.dialogData;
    if (!data) return null;
    if (typeof data === 'object' && (data.licenseText || data.noticeUrl)) {
      return data as LicenseInfo;
    }
    if (typeof data === 'string') {
      return licenses.find(l => l.name.toLowerCase() === data.toLowerCase()) || null;
    }
    return null;
  });

  let selectedLicense = $state<LicenseInfo | null>(null);

  $effect(() => {
    selectedLicense = currentLicense;
  });

  function selectItem(lic: LicenseInfo) {
    selectedLicense = lic;
  }

  function backToList() {
    selectedLicense = null;
  }
</script>

<ContentDialog
  size="large"
  title={selectedLicense ? selectedLicense.name : t('dialogs.licensesTitle')}
  subtitle={selectedLicense ? `${selectedLicense.licenseName}${selectedLicense.version ? ` • ${selectedLicense.version}` : ''}` : undefined}
  icon={!selectedLicense ? 'ShieldCheckmark' : undefined}
  showBackButton={!!(selectedLicense && !currentLicense)}
  onBack={backToList}
  showCloseButton={true}
  onClose={() => uiStore.closeDialog()}
>
  {#snippet topRight()}
    {#if !selectedLicense}
      <Button
        variant="ghost"
        size="icon"
        icon="Script16"
        iconSize={16}
        active={showAll}
        pressed={showAll}
        title={showAll ? t('about.showDirectLicenses') : t('about.showAllLicenses')}
        onclick={() => { showAll = !showAll; }}
      />
    {/if}
  {/snippet}

  {#if selectedLicense}
    <div class="license-text-container">
      {#if selectedLicense.url}
        <div class="license-url-row">
          <InlineLink href={selectedLicense.url} class="license-link">
            <span>{selectedLicense.url}</span>
            <FluentIcon name="Open" size={13} />
          </InlineLink>
        </div>
      {/if}
      {#if selectedLicense.notice}
        <p class="license-notice">{selectedLicense.notice}</p>
      {/if}
      {#if selectedLicense.noticeUrl && selectedLicense.noticeUrl !== selectedLicense.url}
        <div class="license-url-row">
          <InlineLink href={selectedLicense.noticeUrl} class="license-link">
            <span>{selectedLicense.noticeUrl}</span>
            <FluentIcon name="Open" size={13} />
          </InlineLink>
        </div>
      {/if}
      {#if selectedLicense.licenseText}<pre class="license-pre">{selectedLicense.licenseText}</pre>{/if}
    </div>
  {:else}
    {#each groupLicenses(visibleLicenses) as group (group.title)}
      <section class="license-group">
        <h3>{t(group.title)}</h3>
        {#if group.isModelGroup}
          <LicenseGrid entries={group.entries} models onselect={selectItem} />
        {:else}
          <div class="licenses-list">
            {#each group.entries as item (`${item.name}@${item.version}`)}
              <button class="license-item-btn" onclick={() => selectItem(item)}>
                <div class="license-row">
                  <span class="lib-name">{item.name} {item.version}</span>
                  <span class="lib-type">{item.licenseName}</span>
                </div>
                {#if item.url}
                  <span class="lib-url">{item.url}</span>
                {/if}
              </button>
            {/each}
          </div>
        {/if}
      </section>
    {/each}
  {/if}
</ContentDialog>

<style>
  .license-group + .license-group { margin-top: 20px; }
  .license-group h3 { font-size: 15px; font-weight: 600; margin: 0 0 10px; }
  .license-notice { margin: 0; font-size: 13px; line-height: 1.5; user-select: text; }

  .license-text-container {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .license-url-row {
    margin-bottom: 2px;
  }

  .license-url-row :global(.license-link) {
    font-size: 13px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    word-break: break-all;
  }

  .license-pre {
    margin: 0;
    font-family: Consolas, 'Cascadia Code', 'Segoe UI Mono', monospace;
    font-size: 13px;
    line-height: 1.6;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-word;
    background: var(--control-fill);
    border: none;
    border-radius: var(--radius-md);
    padding: 18px 22px;
    user-select: text;
    tab-size: 4;
  }

  .licenses-list {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(280px, 100%), 1fr));
    gap: 12px;
  }

  .license-item-btn {
    background: var(--control-fill);
    border: none;
    border-radius: var(--radius-md);
    padding: 12px 16px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    text-align: left;
    cursor: pointer;
    transition: all var(--transition-fast);
  }

  .license-item-btn:hover {
    background: var(--bg-hover);
  }

  .license-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    width: 100%;
  }

  .lib-name {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .lib-type {
    font-size: 11.5px;
    padding: 2px 8px;
    border-radius: 4px;
    background: var(--accent-subtle);
    color: var(--accent);
    font-weight: 600;
    white-space: nowrap;
  }

  .lib-url {
    font-size: 12px;
    color: var(--text-tertiary);
    word-break: break-all;
  }
</style>
