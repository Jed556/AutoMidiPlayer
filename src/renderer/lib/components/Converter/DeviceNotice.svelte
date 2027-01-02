<script lang="ts">
  import { onMount } from 'svelte';
  import { t } from '../../i18n';
  import { converterStore as converter } from '../../state/converterStore.svelte';
  import { settingsStore } from '../../state/settingsStore.svelte';
  import { dialogBackdrop, dialogScaleIn, dialogScaleOut } from '../../utils/transitions';
  import Button from '../Common/Button.svelte';
  import Checkbox from '../Common/Checkbox.svelte';
  import InlineLink from '../Common/InlineLink.svelte';
  import ContentDialog from '../Dialogs/ContentDialog.svelte';
  import SettingsPathText from '../Text/SettingsPathText.svelte';
  import ModelRequirements from './ModelRequirements.svelte';

  let panel: HTMLDivElement;
  const auto = $derived(settingsStore.settings.midiTranscription.processingDevice === 'auto');
  const [beforeLink, afterLink] = $derived(t(auto ? 'converter.autoDeviceHint' : 'converter.manualDeviceHint').split('{settings}'));

  onMount(() => panel.focus({ preventScroll: true }));
</script>

<!-- Leave the navigation drawer and player outside this view's overlay. -->
<div class="device-backdrop" transition:dialogBackdrop>
  <div class="device-dialog" bind:this={panel} role="dialog" tabindex="-1"
    aria-label={t('converter.localTranscription')} aria-describedby="device-notice-description"
    in:dialogScaleIn out:dialogScaleOut>
    <ContentDialog title={t('converter.localTranscription')} icon="Info" showCloseButton={false}>
      <p id="device-notice-description">
        <SettingsPathText text={beforeLink} /><InlineLink onclick={() => converter.openSettings()}>{t('converter.settings')}</InlineLink><SettingsPathText text={afterLink} />
      </p>
      <ModelRequirements />
      {#snippet footerStart()}
        <Checkbox label={t('accessibility.neverShow')} bind:checked={converter.neverShowDeviceNoticeAgain} />
      {/snippet}
      {#snippet footer()}
        <Button variant="accent" onclick={() => converter.dismissDeviceNotice()}>{t('converter.proceed')}</Button>
      {/snippet}
    </ContentDialog>
  </div>
</div>

<style>
  .device-backdrop {
    position: absolute;
    inset: 0;
    z-index: 10;
    display: grid;
    place-items: center;
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
    padding: 16px;
    background: rgba(0, 0, 0, 0.45);
    border-radius: var(--radius-md);
  }

  .device-dialog {
    display: flex;
    flex-direction: column;
    width: min(100%, 420px);
    max-height: 100%;
    min-height: 0;
    overflow: hidden;
    background: var(--bg-dialog, var(--card-bg));
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-xl);
    outline: none;
  }

  p {
    margin: 0;
    font-size: 13px;
    line-height: 1.5;
    color: var(--text-secondary);
  }
</style>
