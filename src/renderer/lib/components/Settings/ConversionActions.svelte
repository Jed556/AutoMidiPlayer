<script lang="ts">
  import type { ConversionChoice, NonPausingChoice } from '$shared/types/converter';
  import { settingsStore } from '../../state/settingsStore.svelte';
  import { t } from '../../i18n';
  import Dropdown from '../Common/Dropdown.svelte';

  const prefs = $derived(settingsStore.settings.midiTranscription);
  const actions = $derived([
    { value: 'alwaysAsk', label: t('converter.alwaysAsk') },
    { value: 'keepConverting', label: t('converter.keepConverting') },
    { value: 'pauseConversion', label: t('converter.pauseConversion') },
    { value: 'stopConversion', label: t('converter.stopConversion') },
  ]);
</script>

<div class="conversion-actions">
  <div>
    <span>{t('converter.canPause')}</span>
    <Dropdown
      width="100%" portalMenu ariaLabel={t('converter.canPause')}
      value={prefs.whenModelCanPause} options={actions}
      onchange={value => settingsStore.setTranscription('whenModelCanPause', value as ConversionChoice)}
    />
  </div>
  <div>
    <span>{t('converter.cannotPause')}</span>
    <Dropdown
      width="100%" portalMenu ariaLabel={t('converter.cannotPause')}
      value={prefs.whenModelCannotPause} options={actions.filter(item => item.value !== 'pauseConversion')}
      onchange={value => settingsStore.setTranscription('whenModelCannotPause', value as NonPausingChoice)}
    />
  </div>
</div>

<style>
  .conversion-actions { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(210px, 100%), 1fr)); gap: 20px; }
  .conversion-actions > div { display: flex; flex-direction: column; gap: 8px; min-width: 0; font-size: 14px; font-weight: 500; }
</style>
