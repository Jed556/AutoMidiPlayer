<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '../../backend';
  import { t } from '../../i18n';
  import { playbackStore } from '../../state/playbackStore.svelte';
  import { settingsStore } from '../../state/settingsStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import { permissionAlertKey } from '../../utils/accessibility';
  import Button from '../Common/Button.svelte';
  import Checkbox from '../Common/Checkbox.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import ContentDialog from './ContentDialog.svelte';

  let title: HTMLHeadingElement;
  let opening = $state(false);
  const screenRecording = $derived(uiStore.dialogData?.screenRecording === true);
  const lost = $derived(uiStore.dialogData?.lost === true);
  const section = $derived(screenRecording ? 'screenRecording' : 'accessibility');
  const alertKey = $derived(permissionAlertKey(section, lost));
  let requested = $state(false);
  let saving = $state(false);
  let errorKey = $state('');

  async function setNeverShow(checked: boolean) {
    saving = true;
    try {
      await settingsStore.setPermissionAlert(alertKey, !checked);
    } finally {
      saving = false;
    }
  }

  async function openSettings() {
    if (opening) return;
    const requesting = screenRecording && !requested && !lost;
    opening = true;
    errorKey = '';
    try {
      if (!screenRecording) {
        await api.system.openMacosAccessibilitySettings();
      } else if (requesting) {
        requested = true;
        await api.system.requestMacosScreenRecording();
        await playbackStore.refreshMacosPermissions('requested');
      } else {
        await api.system.openMacosScreenRecordingSettings();
      }
    } catch {
      errorKey = requesting ? 'screenRecording.requestFailed' : 'accessibility.openFailed';
    } finally {
      opening = false;
      if (title?.isConnected && uiStore.activeDialog === 'accessibility' && document.activeElement === document.body) {
        title.focus({ preventScroll: true });
      }
    }
  }

  function keepFocus(event: KeyboardEvent) {
    if (event.key !== 'Tab' || uiStore.activeDialog !== 'accessibility') return;
    const controls = title.closest('[role="dialog"]')?.querySelectorAll<HTMLElement>('input:enabled, button:enabled');
    if (!controls?.length) return;
    const first = controls[0];
    const last = controls[controls.length - 1];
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
    return () => {
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus({ preventScroll: true });
    };
  });

  $effect(() => {
    if (uiStore.activeDialog !== 'accessibility') return;
    requested = false;
    errorKey = '';
    // Announce the next permission when the existing dialog changes step.
    screenRecording;
    title.focus({ preventScroll: true });
  });

</script>

<svelte:window onkeydown={keepFocus} />

<ContentDialog showCloseButton={false}>
  {#snippet icon()}
    {#if screenRecording}
      <svg width="20" height="20" viewBox="0 0 32 32" aria-hidden="true">
        <circle cx="16" cy="16" r="12.7" fill="none" stroke="currentColor" stroke-width="2.6" />
        <circle cx="16" cy="16" r="7" fill="currentColor" />
      </svg>
    {:else}
      <FluentIcon name="Keyboard" size={20} />
    {/if}
  {/snippet}
  {#snippet header()}
    <h2 id="accessibility-title" bind:this={title} tabindex="-1">
      {t(`${section}.${lost ? 'lostTitle' : 'title'}`)}
      {#if screenRecording}<span class="optional">{t('screenRecording.optional')}</span>{/if}
    </h2>
  {/snippet}

  <p id="accessibility-description">
    {t(`${section}.${lost ? 'lostDescription' : 'description'}`)}
  </p>
  {#if screenRecording && !requested && !lost}
    <div class="instructions">
      <div class="path">
        <FluentIcon name="ShieldCheckmark" size={16} />
        {t('screenRecording.processOnly')}
      </div>
      <p>{t('screenRecording.fallback')}</p>
    </div>
  {:else}
    <div class="instructions">
      <div class="path">
        <FluentIcon name="ShieldCheckmark" size={16} />
        {t('accessibility.privacy')}
        <FluentIcon name="ChevronRight" size={12} />
        {t(screenRecording ? 'screenRecording.pane' : 'accessibility.pane')}
      </div>
      <p>{t(screenRecording ? 'screenRecording.instructions' : 'accessibility.instructions')}</p>
    </div>
  {/if}
  {#if errorKey}
    <p class="error" role="alert">{t(errorKey)}</p>
  {/if}
  <div class="preference">
    <Checkbox label={t('accessibility.neverShow')} checked={!settingsStore.settings.alerts[alertKey]}
      disabled={opening || saving} onchange={setNeverShow} />
  </div>

  {#snippet footer()}
    <Button variant="secondary" onclick={() => uiStore.closeDialog()}>
      {t(screenRecording ? 'screenRecording.skip' : 'accessibility.stayListening')}
    </Button>
    <Button variant="accent" icon="Open" disabled={opening || saving} onclick={openSettings}>
      {t(screenRecording && !requested && !lost ? 'screenRecording.request' : 'accessibility.open')}
    </Button>
  {/snippet}
</ContentDialog>

<style>
  h2 { margin: 0; font-size: 14px; font-weight: 600; color: var(--text-primary); outline: none; }
  .optional { margin-inline-start: 0.5em; font-size: 12px; font-weight: 400; color: var(--text-secondary); }
  p { margin: 0; font-size: 13px; line-height: 1.5; color: var(--text-secondary); }
  .instructions { margin-top: 14px; padding: 12px 14px; background: var(--control-fill); border-radius: var(--radius-md); }
  .path { display: flex; align-items: center; gap: 7px; flex-wrap: wrap; color: var(--text-primary); font-size: 13px; font-weight: 600; margin-bottom: 6px; }
  .error { margin-top: 12px; color: var(--danger-color); }
  .preference { display: flex; margin-top: 16px; }
</style>
