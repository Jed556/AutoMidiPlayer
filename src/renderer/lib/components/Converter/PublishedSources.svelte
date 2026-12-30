<script lang="ts">
  import { converterStore as converter } from '../../state/converterStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import { t } from '../../i18n';
  import Button from '../Common/Button.svelte';

  let confirming = $state('');
  let error = $state('');

  async function retry(source: string) {
    error = '';
    try {
      await converter.changeModel({ kind: 'refreshPublished', manual: true, source });
    } catch (e) { error = String(e); }
  }

  async function remove(source: string) {
    if (converter.changingModels) return;
    const dialog = uiStore.dialogData;
    try {
      await converter.changeModel({ kind: 'remove', source });
      confirming = '';
      if (!converter.catalog?.sources?.length && uiStore.dialogData === dialog) {
        uiStore.closeDialog();
      }
    } catch (e) { error = String(e); }
  }
</script>

<div class="sources">
  {#each converter.catalog?.sources ?? [] as item (item.source)}
    {const busy = $derived(item.inUse || converter.operation?.modelId.startsWith(item.source + ':'))}
    <section>
      <div class="source">
        <div>
          <strong>{item.name}</strong>
          {#if item.url && item.url !== item.name}<small dir="ltr">{item.url}</small>{/if}
          {#if busy}<small>{t('converter.inUse')}</small>{/if}
        </div>
        {#if item.error}
          <Button icon="ArrowSync" variant="ghost" size="icon" title={t('converter.retrySource')}
            ariaLabel={t('converter.retrySource')} disabled={converter.refreshing || converter.changingModels}
            onclick={() => retry(item.source)} />
        {/if}
        <Button icon="Dismiss" variant="ghost" size="icon" disabled={busy || converter.changingModels}
          ariaLabel={t('converter.unlinkTitle', { name: item.name })} title={t('converter.removeSource')}
          onclick={() => confirming = item.source} />
      </div>
      {#if item.error}<p>{t(item.count ? 'converter.cachedSource' : 'converter.checkFailed')} · {item.error}</p>{/if}
      {#if confirming === item.source}
        <p>{t('converter.removeSourceBody')}</p>
        <div class="actions">
          <Button variant="ghost" onclick={() => confirming = ''}>{t('dialogs.cancel')}</Button>
          <Button variant="ghost" colorMode="danger" disabled={busy || converter.changingModels}
            onclick={() => remove(item.source)}>{t('converter.removeSource')}</Button>
        </div>
      {/if}
    </section>
  {/each}
  {#if error}<p role="alert">{error}</p>{/if}
</div>

<style>
  section + section { margin-top: 12px; border-top: 1px solid var(--border-subtle); padding-top: 12px; }
  .source, .actions { display: flex; align-items: center; gap: 5px; }
  .actions { justify-content: flex-end; margin-top: 6px; }
  .source > div { flex: 1; min-width: 0; }
  .sources { overflow-wrap: anywhere; font-size: 13px; line-height: 1.5; }
  strong { font-weight: 600; }
  small, p { display: block; font-size: 12px; color: var(--text-secondary); margin: 4px 0 0; }
  [role="alert"] { color: var(--status-error); }
</style>
