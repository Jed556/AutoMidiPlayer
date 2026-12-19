<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '../../backend';
  import { t } from '../../i18n';
  import { uiStore } from '../../state/uiStore.svelte';
  import Button from '../Common/Button.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import ContentDialog from './ContentDialog.svelte';

  let title: HTMLHeadingElement;
  let opening = $state(false);
  let errorKey = $state('');
  let checkId = 0;

  async function checkAccess() {
    const id = ++checkId;
    try {
      const granted = await api.system.macosAccessibilityGranted();
      if (id !== checkId || uiStore.activeDialog !== 'accessibility') return;
      if (granted) uiStore.closeDialog();
      else if (errorKey === 'accessibility.checkFailed') errorKey = '';
    } catch {
      if (id === checkId) errorKey = 'accessibility.checkFailed';
    }
  }

  async function openSettings() {
    if (opening) return;
    opening = true;
    errorKey = '';
    try {
      await api.system.openMacosAccessibilitySettings();
    } catch {
      errorKey = 'accessibility.openFailed';
    } finally {
      opening = false;
      if (uiStore.activeDialog === 'accessibility' && document.activeElement === document.body) {
        title.focus({ preventScroll: true });
      }
    }
  }

  function keepFocus(event: KeyboardEvent) {
    if (event.key !== 'Tab' || uiStore.activeDialog !== 'accessibility') return;
    const buttons = title.closest('[role="dialog"]')?.querySelectorAll<HTMLButtonElement>('button:enabled');
    if (!buttons?.length) return;
    const first = buttons[0];
    const last = buttons[buttons.length - 1];
    if (event.shiftKey && (document.activeElement === first || document.activeElement === title)) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  }

  onMount(() => {
    const opener = document.activeElement;
    title.focus({ preventScroll: true });
    void checkAccess();
    return () => {
      ++checkId;
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus({ preventScroll: true });
    };
  });
</script>

<svelte:window onfocus={checkAccess} onkeydown={keepFocus} />

<ContentDialog>
  {#snippet header()}
    <div class="heading">
      <FluentIcon name="Keyboard" size={20} />
      <h2 id="accessibility-title" bind:this={title} tabindex="-1">{t('accessibility.title')}</h2>
    </div>
  {/snippet}

  <p id="accessibility-description">{t('accessibility.description')}</p>
  <div class="instructions">
    <div class="path">
      <FluentIcon name="ShieldCheckmark" size={16} />
      {t('accessibility.privacy')}
      <FluentIcon name="ChevronRight" size={12} />
      {t('accessibility.pane')}
    </div>
    <p>{t('accessibility.instructions')}</p>
  </div>
  {#if errorKey}
    <p class="error" role="alert">{t(errorKey)}</p>
  {/if}

  {#snippet footer()}
    <Button variant="secondary" onclick={() => uiStore.closeDialog()}>{t('dialogs.cancel')}</Button>
    <Button variant="accent" icon="Open" disabled={opening} onclick={openSettings}>
      {t('accessibility.open')}
    </Button>
  {/snippet}
</ContentDialog>

<style>
  .heading, .path { display: flex; align-items: center; gap: 10px; }
  .heading { color: var(--accent); }
  h2 { margin: 0; font-size: 14px; font-weight: 600; color: var(--text-primary); outline: none; }
  p { margin: 0; font-size: 13px; line-height: 1.5; color: var(--text-secondary); }
  .instructions { margin-top: 14px; padding: 12px 14px; background: var(--control-fill); border-radius: var(--radius-md); }
  .path { gap: 7px; flex-wrap: wrap; color: var(--text-primary); font-size: 13px; font-weight: 600; margin-bottom: 6px; }
  .error { margin-top: 12px; color: var(--danger-color); }
</style>
