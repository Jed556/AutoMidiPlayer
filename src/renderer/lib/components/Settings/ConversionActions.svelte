<script lang="ts">
  import type { ConversionChoice, NonPausingChoice } from '$shared/types/converter';
  import { settingsStore } from '../../state/settingsStore.svelte';
  import { t } from '../../i18n';
  import Dropdown from '../Common/Dropdown.svelte';
  import WrappingText from '../Common/WrappingText.svelte';
  import { optionText } from './settingsSearch';

  const prefs = $derived(settingsStore.settings.midiTranscription);
  const actions = $derived([
    { value: 'alwaysAsk', label: t('converter.alwaysAsk') },
    { value: 'keepConverting', label: t('converter.keepConverting') },
    { value: 'pauseConversion', label: t('converter.pauseConversion') },
    { value: 'stopConversion', label: t('converter.stopConversion') },
  ]);
  const nonPausingActions = $derived(actions.filter(item => item.value !== 'pauseConversion'));
</script>

<div class="conversion-actions">
  <div data-search-options={optionText(actions)}>
    <WrappingText text={t('converter.canPause')} />
    <Dropdown
      width="100%" portalMenu ariaLabel={t('converter.canPause')}
      value={prefs.whenModelCanPause} options={actions}
      onchange={value => settingsStore.setTranscription('whenModelCanPause', value as ConversionChoice)}
    />
  </div>
  <div data-search-options={optionText(nonPausingActions)}>
    <WrappingText text={t('converter.cannotPause')} />
    <Dropdown
      width="100%" portalMenu ariaLabel={t('converter.cannotPause')}
      value={prefs.whenModelCannotPause} options={nonPausingActions}
      onchange={value => settingsStore.setTranscription('whenModelCannotPause', value as NonPausingChoice)}
    />
  </div>
</div>

<style>
  .conversion-actions { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(210px, 100%), 1fr)); gap: 20px; }
  .conversion-actions > div { display: flex; flex-direction: column; gap: 8px; min-width: 0; font-size: 14px; font-weight: 500; }
</style>
