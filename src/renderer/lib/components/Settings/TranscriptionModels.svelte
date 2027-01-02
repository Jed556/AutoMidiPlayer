<script lang="ts">
  import { onMount } from 'svelte';
  import type { LocalAddon, ModelChoice, PublishedSource } from '$shared/types/converter';
  import { converterStore as converter } from '../../state/converterStore.svelte';
  import { settingsStore } from '../../state/settingsStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import { tooltipManager } from '../../ui/tooltipManager.svelte';
  import { t } from '../../i18n';
  import { modelSize } from '../Converter/presentation';
  import { confirmProvider, deleteDownload, unlinkSource } from '../Converter/modelDialogs';
  import Button from '../Common/Button.svelte';
  import VisibilityIcon from '../Icons/VisibilityIcon.svelte';
  import SourceLink from '../Common/Sources/SourceLink.svelte';
  import SourceRow from '../Common/Sources/SourceRow.svelte';
  import SourceTag from '../Common/Sources/SourceTag.svelte';
  import OverflowText from '../Text/OverflowText.svelte';
  import OrderedSources from '../Common/Sources/OrderedSources.svelte';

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
    const address = choice.official?.url ?? source?.url;
    return address?.replace(/^https:\/\/github\.com\/([^/]+\/[^/]+)\/releases\/latest\/download\/manifest\.json$/, 'https://github.com/$1')
      || choice.local?.endpoint || choice.local?.name || choice.published?.name;
  }

  function issueLabel(error: string | null, cached: boolean) {
    const http = error?.match(/\bHTTP\s+([45]\d{2})\b/i);
    if (http) return `HTTP ${http[1]}`;
    if (/^Incompatible\b/i.test(error ?? '')) return t('converter.incompatibleCatalog');
    return cached ? t('converter.refreshFailed') : t('sourceHealth.unavailable');
  }

  function openIssue(name: string, detail: string) {
    tooltipManager.hide(true);
    void uiStore.showActionDialog({
      title: name, icon: 'ErrorCircle', iconColor: 'var(--status-error)', body: detail,
      cancelButton: { text: t('dialogs.close') },
    });
  }
</script>

{#snippet sourceIssue(name: string, context: 'cachedSource' | 'sourceUnavailable' | 'checkFailed', error: string | null)}
  {const summary = $derived(t(`converter.${context}`))}
  {const detail = $derived(error ? `${summary} · ${error}` : summary)}
  <SourceTag icon="ErrorCircle" tone="error" status label={issueLabel(error, context === 'cachedSource')}
    title={detail} actionLabel="{name} · {detail}" onopen={() => openIssue(name, detail)} />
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
      {const sourceId = $derived(official?.url ?? local?.source ?? published?.source ?? entry.id)}
      {const address = $derived(origin(choice, catalog))}
      {const active = $derived(converter.operation?.modelId === entry.id)}
      {const visible = $derived(!converter.hiddenModels.has(entry.id))}
      {const cachedError = $derived(official?.error ?? catalog?.error)}
      {const serviceError = $derived(local?.error ?? published?.error)}
      {const downloadable = $derived(!local && !published?.endpoint)}
      {const needDownload = $derived(!installed || choice.needsWorker || choice.update)}
      {const verifying = $derived(choice.localCandidate && converter.checkingLocal)}
      {const size = $derived(modelSize(needDownload ? choice.downloadBytes ?? entry.bytes : installed?.model.bytes ?? entry.bytes))}
      <SourceRow {sourceId} name={entry.name} embedded={converter.catalog?.icons?.[sourceId]}
        official={!!official} muted={!visible}
        fallback={published?.endpoint ? 'Globe' : local?.endpoint ? 'PlugConnected' : local ? 'Document' : 'SparkCube'}>
        {#snippet details()}
          {#if address && address !== entry.name}
            {#if (official || catalog) && address.startsWith('https://')}
              <SourceLink url={address} section={t('settings.transcriptionModels')} />
            {:else}
              <div class="source-link" dir="ltr"><OverflowText text={address} showTooltip="overflow" /></div>
            {/if}
          {/if}
        {/snippet}
        {#snippet tags()}
          {#if published?.endpoint || local}
            <SourceTag label={published?.endpoint ? t('converter.hosted') : local?.endpoint ? t('converter.localApi') : t('converter.local')} />
          {/if}
          {#if !published?.endpoint && !local?.endpoint && entry.bytes}
            <SourceTag icon="DocumentDatabase24" size={14} label={size} />
          {/if}
          {#if active}
            <SourceTag tone="active" status label="{converter.operationLabel} {converter.operationPercent}" />
          {:else if verifying}
            <SourceTag status label={t('converter.verifying')} />
          {:else if choice.inUse}
            <SourceTag icon="Edit" label={t('converter.inUse')} />
          {:else if installed && !choice.needsWorker}
            <SourceTag icon="Checkmark" size={14} label={t('converter.installed')} />
          {/if}
          {#if serviceError}
            {@render sourceIssue(entry.name, 'sourceUnavailable', serviceError)}
          {:else if cachedError}
            {@render sourceIssue(entry.name, 'cachedSource', cachedError)}
          {/if}
        {/snippet}
        {#snippet actions()}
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
          <Button variant="ghost" size="icon" pressed={visible} disabled={busy || dragging}
            ariaLabel={t('converter.showModel', { name: entry.name })}
            title={t(visible ? 'converter.hideModel' : 'converter.showModel', { name: entry.name })}
            onclick={() => void toggle(entry.id, !visible)}>
            <VisibilityIcon {visible} />
          </Button>
        {/snippet}
      </SourceRow>
    {/snippet}
  </OrderedSources>

  {#each missing as source (source.source)}
    <div class="source-row unavailable">
      <SourceRow sourceId={source.source} name={source.name || source.url} fallback="Globe" official={false}>
        {#snippet details()}
          {#if source.url && source.url !== source.name}
            <SourceLink url={source.url} section={t('settings.transcriptionModels')} />
          {/if}
        {/snippet}
        {#snippet tags()}
          {@render sourceIssue(source.name || source.url, 'checkFailed', source.error)}
        {/snippet}
        {#snippet actions()}{@render sourceActions(source.name, source, true)}{/snippet}
      </SourceRow>
    </div>
  {/each}
</div>

<style>
  .model-list { min-width: 0; }
  p, .source-link { color: var(--text-secondary); font-size: 12px; line-height: 1.5; }
  p { margin: 0 0 10px; }
  .source-link { min-width: 0; grid-column: 1; min-height: 20px; }
  .error { color: color-mix(in srgb, var(--danger-color) 75%, var(--text-primary)); overflow-wrap: anywhere; }
  .unavailable { display: flex; align-items: center; border-top: 1px solid var(--border-subtle); padding: 10px 0; }
</style>
