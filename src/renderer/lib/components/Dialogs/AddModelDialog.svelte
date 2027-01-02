<script lang="ts">
  import type { ModelLink } from '$shared/types/ipc';
  import { api } from '../../backend';
  import { converterStore as converter } from '../../state/converterStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import { t } from '../../i18n';
  import Button from '../Common/Button.svelte';
  import SlidingTabs from '../Common/SlidingTabs.svelte';
  import ContentDialog from './ContentDialog.svelte';

  let { dialog }: { dialog: { title: string; modelLink?: ModelLink; _resolve: (outcome: string) => void } } = $props();
  const link = $derived(dialog.modelLink);
  const tabs = $derived([
    { id: 'published', title: '', label: t('converter.published'), icon: 'Globe' },
    { id: 'local', title: '', label: t('converter.localModel'), icon: 'Document' },
    { id: 'service', title: '', label: t('converter.localApi'), icon: 'PlugConnected' },
  ]);
  let method = $state('published');
  let address = $state('');
  let published = $state('');
  let picking = $state(false);
  let error = $state('');
  const busy = $derived(picking || converter.changingModels);

  async function add(kind: 'file' | 'folder' | 'service' | 'published', event?: Event) {
    const request = dialog;
    if (uiStore.dialogData !== request || busy) return;
    if (link && kind !== 'published') return;
    const url = kind === 'service' ? address.trim() : link?.url ?? published.trim();
    const pickingFile = kind === 'file' || kind === 'folder';
    if (!pickingFile && !url) return;
    error = '';
    // Release focus before WebView disables and replaces the picker.
    if (event?.currentTarget && event.currentTarget instanceof HTMLElement) event.currentTarget.blur();
    picking = true;
    try {
      const path = !pickingFile ? '' :
        await api.converter.pickModel(t(kind === 'folder' ? 'converter.pickFolder' : 'converter.pickFile'), kind === 'folder');
      if (uiStore.dialogData !== request || (pickingFile && !path)) return;
      const added = await converter.changeModel(kind === 'published'
        ? { kind: 'subscribe', address: url, model: link?.model ?? undefined }
        : kind === 'service' ? { kind: 'connect', address: url }
        : { kind: 'add', path: path! });
      if (added && uiStore.dialogData === request) {
        request._resolve('Confirmed');
        uiStore.closeDialog();
      }
    } catch (e) {
      error = String(e);
    } finally {
      picking = false;
    }
  }

  function submit(event: KeyboardEvent) {
    if (event.key !== 'Enter' || event.isComposing) return;
    event.preventDefault();
    void add(method === 'service' ? 'service' : 'published', event);
  }
</script>

<ContentDialog title={dialog.title} icon="SparkCube">
  {#snippet toolbar()}
    {#if !link}
      <SlidingTabs {tabs} value={method} label={dialog.title} idPrefix="add-model" panelId="add-model-panel"
        disabled={busy} onselect={id => { method = id; error = ''; }} />
    {/if}
  {/snippet}

  {#if link}
    <div class="review">
      <p>{t('converter.reviewSource')}</p>
      <p class="catalog-address" dir="ltr">{link.url}</p>
      {#if link.model}<p>{t('converter.linkedModel', { id: link.model })}</p>{/if}
    </div>
  {:else}
    {#key method}
      <div class="method-panel" role="tabpanel" id="add-model-panel" aria-labelledby={'add-model-' + method}>
        {#if method === 'published'}
          <label for="published-source">{t('converter.publishedHint')}</label>
          <input id="published-source" type="url" spellcheck="false" autocomplete="off" bind:value={published}
            placeholder="https://github.com/owner/repo" disabled={busy} maxlength="2048" dir="ltr"
            oninput={() => error = ''} onkeydown={submit} />
        {:else if method === 'local'}
          <p>{t('converter.linkHint')}</p>
        {:else}
          <label for="provider-address">{t('converter.apiHint')}</label>
          <input id="provider-address" type="url" spellcheck="false" autocomplete="off" bind:value={address}
            placeholder="http://127.0.0.1:8765" disabled={busy} maxlength="2048" dir="ltr"
            oninput={() => error = ''} onkeydown={submit} />
        {/if}
      </div>
    {/key}
  {/if}

  {#if error}
    <p class="feedback error" role="alert">{error}</p>
  {:else if converter.changingModels}
    <p class="feedback" role="status">{t('converter.checkingModel')}</p>
  {/if}

  {#snippet footer()}
    <Button variant="secondary" onclick={() => uiStore.closeDialog()}>{t('dialogs.cancel')}</Button>
    {#if link || method === 'published'}
      <Button variant="accent" icon="Add" disabled={busy || (!link && !published.trim())}
        onclick={e => add('published', e)}>{t('converter.addSource')}</Button>
    {:else if method === 'local'}
      <Button variant="secondary" icon="Folder" disabled={busy} onclick={e => add('folder', e)}>{t('converter.pickFolder')}</Button>
      <Button variant="accent" icon="Document" disabled={busy} onclick={e => add('file', e)}>{t('converter.pickFile')}</Button>
    {:else}
      <Button variant="accent" icon="PlugConnected" disabled={busy || !address.trim()}
        onclick={e => add('service', e)}>{t('converter.connect')}</Button>
    {/if}
  {/snippet}
</ContentDialog>

<style>
  .method-panel, .review { display: grid; gap: 12px; min-width: 0; }
  .method-panel { padding-top: 12px; animation: panel-in var(--anim-duration) cubic-bezier(.16, 1, .3, 1); }
  p, label { font-size: 12px; color: var(--text-secondary); line-height: 1.5; margin: 0; overflow-wrap: anywhere; }
  .feedback { margin-top: 12px; }
  .error { color: var(--status-error); }
  .catalog-address, input {
    min-width: 0;
    width: 100%;
    box-sizing: border-box;
    padding: 8px 10px;
    font: inherit;
    font-size: 13px;
    color: var(--text-primary);
    background: var(--control-fill);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
  }
  .catalog-address { user-select: text; }
  input:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  @keyframes panel-in {
    from { opacity: 0; transform: translateY(-5px); }
    to { opacity: 1; transform: none; }
  }
  @media (prefers-reduced-motion: reduce) { .method-panel { animation: none; } }
  :global(.no-animations) .method-panel { animation: none; }
</style>
