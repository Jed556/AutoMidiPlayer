<script lang="ts">
  import type { Snippet } from 'svelte';
  import { fromAction } from 'svelte/attachments';
  import { uiStore } from '../../state/uiStore.svelte';
  import { easedDialogResize } from '../../actions/easedDialogResize';
  import { dialogBackdrop, dialogScaleIn, dialogScaleOut } from '../../utils/transitions';
  import EditDialog from './EditDialog.svelte';
  import UpdateDialog from './UpdateDialog.svelte';
  import FileIssuesDialog from './FileIssuesDialog.svelte';
  import SourceAccountDialog from './SourceAccountDialog.svelte';
  import SourceHealthDialog from './SourceHealthDialog.svelte';
  import ResetConfirmDialog from './ResetConfirmDialog.svelte';
  import ThirdPartyLicensesDialog from './ThirdPartyLicensesDialog.svelte';
  import ActionDialog from './ActionDialog.svelte';
  import AddModelDialog from './AddModelDialog.svelte';
  import AccessibilityDialog from './AccessibilityDialog.svelte';
  import PedalSettingsDialog from './PedalSettingsDialog.svelte';
  import SheetLegendDialog from './SheetLegendDialog.svelte';
  import PlaylistDialog from './PlaylistDialog.svelte';
  import ReleaseNotesDialog from './ReleaseNotesDialog.svelte';
  import AccentColorPicker from '../Settings/AccentColorPicker.svelte';

  let { onreset }: { onreset: () => Promise<void> } = $props();
  let colorPicker = $state<ReturnType<typeof AccentColorPicker>>();

  function handleBackdrop(e: MouseEvent) {
    if (e.target === e.currentTarget) {
      uiStore.closeDialog();
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' && uiStore.activeDialog) {
      if (colorPicker?.cancelSampling()) return;
      uiStore.closeDialog();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#snippet dialog(content: Snippet, onhidden?: () => void)}
  <div
    class="dialog-backdrop"
    transition:dialogBackdrop|global
    onoutroend={onhidden}
    onclick={handleBackdrop}
    role="presentation"
  >
    <div
      class="dialog-box dialog-{uiStore.activeDialog}"
      {@attach fromAction(easedDialogResize, () => ['fileIssues', 'sourceAccount', 'sourceHealth', 'addModel'].includes(uiStore.activeDialog ?? ''))}
      style={uiStore.dialogData?.dialogMaxWidth ? `max-width: ${uiStore.dialogData.dialogMaxWidth}px;` : undefined}
      in:dialogScaleIn|global
      out:dialogScaleOut|global
      role="dialog"
      aria-modal="true"
      aria-label={uiStore.activeDialog === 'addModel' ? uiStore.dialogData?.title : undefined}
      aria-labelledby={uiStore.activeDialog === 'sourceHealth' ? 'source-health-title'
        : uiStore.activeDialog === 'accentColor' ? 'accent-picker-title'
        : uiStore.activeDialog === 'accessibility' ? 'accessibility-title' : undefined}
      aria-describedby={uiStore.activeDialog === 'accessibility' ? 'accessibility-description' : undefined}
    >
      {@render content()}
    </div>
  </div>
{/snippet}

{#if uiStore.activeDialog === 'accentColor'}
  <!-- Keep the draft mounted while the dialog transitions away for screen capture. -->
  <AccentColorPicker bind:this={colorPicker} {...uiStore.dialogData} {dialog} />
{:else if uiStore.activeDialog}
  {#snippet content()}
    {#if uiStore.activeDialog === 'edit'}
      <EditDialog />
    {:else if uiStore.activeDialog === 'update'}
      <UpdateDialog />
    {:else if uiStore.activeDialog === 'fileIssues'}
      <FileIssuesDialog />
    {:else if uiStore.activeDialog === 'sourceAccount'}
      {#key uiStore.dialogData.id}<SourceAccountDialog source={uiStore.dialogData} />{/key}
    {:else if uiStore.activeDialog === 'sourceHealth'}
      {#key uiStore.dialogData.id}<SourceHealthDialog source={uiStore.dialogData} />{/key}
    {:else if uiStore.activeDialog === 'resetConfirm'}
      <ResetConfirmDialog {onreset} />
    {:else if uiStore.activeDialog === 'licenses'}
      <ThirdPartyLicensesDialog />
    {:else if uiStore.activeDialog === 'addModel'}
      {#key uiStore.dialogData}<AddModelDialog dialog={uiStore.dialogData} />{/key}
    {:else if uiStore.activeDialog === 'action'}
      <ActionDialog />
    {:else if uiStore.activeDialog === 'accessibility'}
      <AccessibilityDialog />
    {:else if uiStore.activeDialog === 'pedalSettings'}
      <PedalSettingsDialog />
    {:else if uiStore.activeDialog === 'sheetLegend'}
      <SheetLegendDialog />
    {:else if uiStore.activeDialog === 'playlist'}
      <PlaylistDialog />
    {:else if uiStore.activeDialog === 'releaseNotes'}
      <ReleaseNotesDialog />
    {/if}
  {/snippet}
  {@render dialog(content)}
{/if}

<style>
  .dialog-backdrop {
    position: fixed;
    inset: 0;
    z-index: 1000;
    background: rgba(0, 0, 0, 0.45);
    display: grid;
    place-items: center;
    grid-template-areas: 'dialog';
    user-select: none;
  }

  .dialog-box {
    grid-area: dialog;
    background: var(--bg-dialog, var(--card-bg, #27272A));
    border: none;
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-xl);
    overflow: hidden;
    display: flex;
    flex-direction: column;
    min-height: 0;
    max-width: calc(100vw - 32px);
    max-height: calc(100dvh - 32px);
    transform-origin: center center;
    will-change: transform, opacity;
  }

  .dialog-box.dialog-edit {
    width: 620px;
  }

  .dialog-box.dialog-accentColor {
    width: 336px;
  }

  .dialog-box.dialog-update {
    width: min(580px, calc(100vw - 32px));
    max-height: min(720px, calc(100dvh - 32px));
  }

  .dialog-box.dialog-releaseNotes {
    width: min(760px, 80vw);
    min-width: min(500px, calc(100vw - 32px));
    height: min(740px, 84vh);
    min-height: min(420px, 65vh);
  }

  .dialog-box.dialog-releaseNotes :global(.dialog-header) {
    padding-top: 24px;
  }

  .dialog-box.dialog-releaseNotes :global(.hdr-title + .hdr-subtitle) {
    margin-top: 0;
    line-height: 1;
  }

  .dialog-box.dialog-releaseNotes :global(.icon-wrap) {
    align-self: stretch;
    width: 24px;
  }

  .dialog-box.dialog-releaseNotes :global(.icon-wrap > svg) {
    /* The notepad fills 20 of its 24 viewBox units vertically. */
    height: 120%;
    width: auto;
  }

  .dialog-box.dialog-fileIssues {
    width: 640px;
  }

  .dialog-box.dialog-sourceHealth {
    max-height: min(912px, 90dvh);
  }

  .dialog-box.dialog-resetConfirm {
    width: 420px;
  }

  .dialog-box.dialog-action,
  .dialog-box.dialog-addModel,
  .dialog-box.dialog-accessibility,
  .dialog-box.dialog-sourceAccount,
  .dialog-box.dialog-sourceHealth,
  .dialog-box.dialog-pedalSettings,
  .dialog-box.dialog-sheetLegend,
  .dialog-box.dialog-playlist {
    width: 480px;
  }

  .dialog-box.dialog-licenses {
    width: min(960px, 75vw);
    min-width: min(560px, calc(100vw - 32px));
    height: min(780px, 84vh);
    min-height: min(480px, 75vh);
  }
</style>
