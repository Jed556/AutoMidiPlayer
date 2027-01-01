<script lang="ts">
  import type { ModelLink } from '$shared/types/ipc';
  import { api } from '../../backend';
  import { converterStore as converter } from '../../state/converterStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import { t } from '../../i18n';
  import Button from '../Common/Button.svelte';

  const link = $derived(uiStore.dialogData?.modelLink as ModelLink | undefined);
  let address = $state('');
  let published = $state('');
  let picking = $state(false);
  // Successive requests can reuse the same component during the dialog transition.
  let error = $state.raw<{ dialog: object; message: string }>();
  const busy = $derived(picking || converter.changingModels);

  async function add(kind: 'file' | 'folder' | 'service' | 'published', event?: MouseEvent, review?: ModelLink) {
    const dialog = uiStore.dialogData;
    if (!dialog || busy || dialog.modelLink !== review) return;
    error = undefined;
    // Release focus before disabling and replacing the picker. Otherwise
    // WebView dispatches blur into the icon while Svelte removes the dialog.
    if (event?.currentTarget && event.currentTarget instanceof HTMLElement) event.currentTarget.blur();
    picking = true;
    try {
      const pickingFile = kind === 'file' || kind === 'folder';
      const path = !pickingFile ? '' :
        await api.converter.pickModel(t(kind === 'folder' ? 'converter.pickFolder' : 'converter.pickFile'), kind === 'folder');
      if (uiStore.dialogData !== dialog || (pickingFile && !path)) return;
      const added = await converter.changeModel(kind === 'published'
        ? { kind: 'subscribe', address: review?.url ?? published.trim(), model: review?.model ?? undefined }
        : kind === 'service' ? { kind: 'connect', address: address.trim() }
        : { kind: 'add', path: path! });
      if (added && uiStore.dialogData === dialog) {
        dialog._resolve('Confirmed');
        uiStore.closeDialog();
      }
    } catch (e) {
      error = { dialog, message: String(e) };
    } finally {
      picking = false;
    }
  }
</script>

<div class="custom-model">
  {#if link}
    <section>
      <h3>{t('converter.published')}</h3>
      <p>{t('converter.reviewSource')}</p>
      <p class="catalog-address" dir="ltr">{link.url}</p>
      {#if link.model}<p>{t('converter.linkedModel', { id: link.model })}</p>{/if}
      <div class="buttons">
        <Button variant="ghost" colorMode="accent" icon="Add" disabled={busy}
          onclick={e => add('published', e, link)}>{t('converter.addSource')}</Button>
      </div>
    </section>
  {:else}
    <section>
      <h3>{t('converter.localModel')}</h3>
      <p>{t('converter.linkHint')}</p>
      <div class="buttons">
        <Button variant="ghost" icon="Document" disabled={busy} onclick={e => add('file', e)}>{t('converter.pickFile')}</Button>
        <Button variant="ghost" icon="Folder" disabled={busy} onclick={e => add('folder', e)}>{t('converter.pickFolder')}</Button>
      </div>
    </section>
    <section>
      <h3><label for="provider-address">{t('converter.localApi')}</label></h3>
      <p>{t('converter.apiHint')}</p>
      <div class="address">
        <input id="provider-address" type="url" spellcheck="false" autocomplete="off" bind:value={address}
          placeholder="http://127.0.0.1:8765" disabled={busy} maxlength="2048"
          onkeydown={e => { if (e.key === 'Enter' && address.trim()) { e.preventDefault(); void add('service'); } }} />
        <Button variant="ghost" colorMode="accent" icon="PlugConnected" disabled={busy || !address.trim()}
          onclick={e => add('service', e)}>{t('converter.connect')}</Button>
      </div>
    </section>
    <section>
      <h3><label for="published-source">{t('converter.published')}</label></h3>
      <p>{t('converter.publishedHint')}</p>
      <div class="address">
        <input id="published-source" type="url" spellcheck="false" autocomplete="off" bind:value={published}
          placeholder="https://github.com/owner/repo" disabled={busy} maxlength="2048"
          onkeydown={e => { if (e.key === 'Enter' && published.trim()) { e.preventDefault(); void add('published'); } }} />
        <Button variant="ghost" colorMode="accent" icon="Add" disabled={busy || !published.trim()}
          onclick={e => add('published', e)}>{t('converter.addSource')}</Button>
      </div>
    </section>
  {/if}
  {#if error && error.dialog === uiStore.dialogData}
    <p class="error" role="alert">{error.message}</p>
  {:else if converter.changingModels}
    <p role="status">{t('converter.checkingModel')}</p>
  {/if}
</div>

<style>
  .custom-model { display: grid; gap: 16px; min-width: 0; }
  h3 { font-size: 14px; font-weight: 600; margin: 0 0 5px; }
  p { font-size: 13px; color: var(--text-secondary); line-height: 1.5; margin: 0; overflow-wrap: anywhere; }
  section + section { padding-top: 16px; border-top: 1px solid var(--border-subtle); }
  .buttons, .address { display: flex; gap: 6px; align-items: center; flex-wrap: wrap; margin-top: 9px; }
  .buttons { margin-left: -9px; }
  .catalog-address {
    margin: 10px 0;
    padding: 9px 11px;
    border-radius: var(--radius-md);
    background: var(--control-fill);
    color: var(--text-primary);
    user-select: text;
  }
  .error { color: var(--status-error); }
  input {
    flex: 1 1 180px;
    min-width: 0;
    height: 36px;
    box-sizing: border-box;
    padding: 0 10px;
    font: inherit;
    font-size: 13px;
    color: var(--text-primary);
    background: var(--control-fill);
    border: 1px solid transparent;
    border-radius: var(--radius-md);
    outline: none;
  }
  input:hover:not(:disabled) { background: var(--control-fill-hover); }
  input:focus { border-color: var(--accent); box-shadow: 0 0 0 2px var(--accent-glow); }
</style>
