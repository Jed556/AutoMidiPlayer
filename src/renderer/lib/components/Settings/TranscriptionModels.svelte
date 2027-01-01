<script lang="ts">
  import { onMount } from 'svelte';
  import type { LocalAddon, ModelChoice, PublishedSource } from '$shared/types/converter';
  import { converterStore as converter } from '../../state/converterStore.svelte';
  import { settingsStore } from '../../state/settingsStore.svelte';
  import { t } from '../../i18n';
  import { modelSize } from '../Converter/presentation';
  import { confirmProvider, deleteDownload, unlinkSource } from '../Converter/modelDialogs';
  import Button from '../Common/Button.svelte';
  import ToggleSwitch from '../Common/ToggleSwitch.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import DiscoverySourceIcon from '../Discovery/DiscoverySourceIcon.svelte';
  import OverflowText from '../Text/OverflowText.svelte';
  import WrappingText from '../Text/WrappingText.svelte';
  import OrderedSources from './OrderedSources.svelte';

  let dragging = $state(false);
  let saving = $state(false);
  let retryError = $state('');
  const busy = $derived(saving || converter.changingModels || converter.deletingModels);
  const refreshing = $derived(converter.scanning || converter.refreshing);
  const models = $derived(converter.orderedModels);
  // A failed first fetch has no model to attach its error or controls to.
  const missing = $derived((converter.catalog?.sources ?? []).filter(source => !source.count));

  onMount(() => { void converter.loadModelSettings(); });

  async function reorder(order: ModelChoice[]) {
    saving = true;
    try { await settingsStore.setTranscription('modelOrder', order.map(choice => choice.entry.id)); }
    finally { saving = false; }
  }

  async function toggle(id: string, visible: boolean) {
    saving = true;
    try { await converter.setModelVisible(id, visible); }
    finally { saving = false; }
  }

  async function retry(source?: PublishedSource | LocalAddon) {
    retryError = '';
    try {
      if (!source) await converter.refresh(true);
      else if ('url' in source) await converter.changeModel({ kind: 'refreshPublished', manual: true, source: source.source });
      else await converter.scanModels(true);
    } catch (error) { retryError = String(error); }
  }

  function origin(choice: ModelChoice, source?: PublishedSource) {
    const address = choice.official?.url ?? source?.url ?? choice.local?.endpoint;
    return address?.replace(/^https:\/\/github\.com\/([^/]+\/[^/]+)\/releases\/latest\/download\/manifest\.json$/, 'github.com/$1')
      || choice.local?.name || choice.published?.name;
  }
</script>

{#snippet trust(official: boolean)}
  <span class="trust">
    <FluentIcon name={official ? 'ShieldTask16' : 'AddSquare24'} size={13} />
    {t(official ? 'settings.sourceOfficial' : 'settings.sourceCustom')}
  </span>
{/snippet}

{#snippet sourceActions(name: string, source: LocalAddon | PublishedSource | undefined, failed: boolean)}
  {#if failed}
    <Button variant="ghost" size="icon" icon="ArrowSync" disabled={busy || refreshing}
      title={t('converter.retryModelSource', { name })} onclick={() => void retry(source)} />
  {/if}
  {#if source}
    <Button variant="ghost" size="icon" colorMode="danger" icon="Dismiss"
      disabled={busy || converter.sourceInUse(source.source)}
      title={t('converter.removeModelSource', { name })} onclick={() => void unlinkSource(source)} />
  {/if}
{/snippet}

<div class="model-list">
  {#if converter.catalogError || retryError}
    <p class="error" role="alert">{retryError || converter.catalogError}</p>
  {:else if !converter.catalog}
    <p role="status">{t('converter.refreshing')}…</p>
  {:else if models.length && !converter.visibleModels.length}
    <p role="status">{t('converter.allHidden')}</p>
  {/if}
  <OrderedSources items={models} label={t('settings.transcriptionModels')} keyOf={row => row.entry.id}
    handleLabel={row => t('converter.reorderModel', { name: row.entry.name })}
    {busy} bind:dragging onreorder={reorder}>
    {#snippet children(choice)}
      {const { entry, installed, local, published, official } = $derived(choice)}
      {const catalog = $derived(published && converter.publishedSources.get(published.source))}
      {const source = $derived(local ?? catalog)}
      {const address = $derived(origin(choice, catalog))}
      {const active = $derived(converter.operation?.modelId === entry.id)}
      {const visible = $derived(!converter.hiddenModels.has(entry.id))}
      {const cachedError = $derived(official?.error ?? catalog?.error)}
      {const serviceError = $derived(local?.error ?? published?.error)}
      {const downloadable = $derived(!local && !published?.endpoint)}
      {const needDownload = $derived(!installed || choice.needsWorker || choice.update)}
      {const verifying = $derived(choice.localCandidate && converter.checkingLocal)}
      {const size = $derived(modelSize(needDownload ? choice.downloadBytes ?? entry.bytes : installed?.model.bytes ?? entry.bytes))}
      <span class={['model-icon', { muted: !visible }]}>
        <DiscoverySourceIcon sourceId={entry.id} size={56} radius={10} framed
          fallback={published?.endpoint ? 'Globe' : local?.endpoint ? 'PlugConnected' : local ? 'Document' : 'Layer'} />
      </span>
      <div class="identity">
        <strong class={{ muted: !visible }}><WrappingText text={entry.name} /></strong>
        {#if address && address !== entry.name}
          <div class="source-link" dir="ltr"><OverflowText text={address} showTooltip="overflow" /></div>
        {/if}
        <div class="source-tags">
          {@render trust(!!official)}
          <span>{published?.endpoint ? t('converter.hosted') : local?.endpoint ? t('converter.localApi')
            : local ? t('converter.local') : t('converter.onDevice')}</span>
          {#if !published?.endpoint && !local?.endpoint && entry.bytes}<span>{size}</span>{/if}
          {#if active}
            <span class="active" role="status">{converter.operationLabel} {converter.operationPercent}</span>
          {:else if verifying}
            <span>{t('converter.verifying')}</span>
          {:else if choice.inUse}
            <span>{t('converter.inUse')}</span>
          {:else if installed && !choice.needsWorker}
            <span>{t('converter.installed')}</span>
          {/if}
        </div>
        <div class="source-actions">
          {#if local?.requiresApproval}
            <Button icon="PlugConnected" variant="ghost" size="icon" title={t('converter.connect')}
              disabled={busy} onclick={() => void confirmProvider(choice)} />
          {/if}
          {#if downloadable && needDownload}
            <Button icon="ArrowDownload" variant="ghost" size="icon"
              title={choice.update ? t('converter.update', { model: entry.name, size }) : t('converter.download', { model: entry.name })}
              disabled={!converter.canDeleteModels || verifying || busy}
              onclick={() => void converter.run('download', choice)} />
          {/if}
          {#if installed?.managed}
            <Button icon="Delete" variant="ghost" size="icon" colorMode="danger" title={t('converter.remove', { model: entry.name })}
              disabled={!converter.canDeleteModels || choice.inUse || busy} onclick={() => void deleteDownload(choice)} />
          {/if}
          {@render sourceActions(entry.name, source, !!(cachedError || serviceError))}
          <ToggleSwitch title={t('converter.showModel', { name: entry.name })} checked={visible}
            disabled={busy || dragging} onchange={enabled => void toggle(entry.id, enabled)} />
        </div>
        {#if serviceError || cachedError}
          <small class="error">
            <FluentIcon name="Warning" size={13} />
            <span>{t(serviceError ? 'converter.sourceUnavailable' : 'converter.cachedSource')} · {serviceError || cachedError}</span>
          </small>
        {/if}
      </div>
    {/snippet}
  </OrderedSources>

  {#each missing as source (source.source)}
    <div class="source-row unavailable">
      <DiscoverySourceIcon sourceId={source.source} size={56} radius={10} fallback="Globe" framed />
      <div class="identity">
        <strong><WrappingText text={source.name || source.url} /></strong>
        {#if source.url && source.url !== source.name}
          <div class="source-link" dir="ltr"><OverflowText text={source.url} showTooltip="overflow" /></div>
        {/if}
        <div class="source-tags">{@render trust(false)}</div>
        <small class="error"><FluentIcon name="Warning" size={13} />
          <span>{t('converter.checkFailed')}{source.error ? ' · ' + source.error : ''}</span>
        </small>
        <div class="source-actions">{@render sourceActions(source.name, source, true)}</div>
      </div>
    </div>
  {/each}
</div>

<style>
  .model-list { min-width: 0; container-type: inline-size; }
  p, small, .source-link, .source-tags { color: var(--text-secondary); font-size: 12px; line-height: 1.5; }
  p { margin: 0 0 10px; }
  .model-icon { display: flex; flex: none; }
  .muted { opacity: .62; }
  .identity {
    display: grid; grid-template-columns: minmax(0, 1fr) auto; flex: 1; min-width: 0;
    margin-inline-start: 12px; column-gap: 12px; overflow-wrap: anywhere;
  }
  strong { grid-column: 1; font-size: 13px; font-weight: 600; line-height: 20px; }
  .source-link { min-width: 0; grid-column: 1; min-height: 20px; }
  .source-tags, .trust, .source-actions { display: flex; align-items: center; }
  .source-tags { grid-column: 1; gap: 2px 10px; flex-wrap: wrap; margin-top: 2px; }
  .trust { gap: 4px; }
  .source-actions { grid-column: 2; grid-row: 1 / 4; align-self: center; gap: 4px; }
  .source-actions :global(.toggle-container) { margin-inline-start: 5px; }
  .active { color: var(--accent-color); }
  .error { display: flex; align-items: baseline; gap: 5px; color: color-mix(in srgb, var(--danger-color) 75%, var(--text-primary)); overflow-wrap: anywhere; }
  small.error { grid-column: 1 / -1; margin-top: 4px; }
  .error :global(svg) { flex: none; align-self: flex-start; margin-top: 2px; }
  .unavailable { display: flex; align-items: center; border-top: 1px solid var(--border-subtle); padding: 10px 0; }
  @container (max-width: 405px) {
    .source-actions { grid-row: auto; grid-column: 1 / -1; justify-self: end; margin-top: 4px; }
  }
</style>
