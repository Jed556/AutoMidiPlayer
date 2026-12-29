<script lang="ts">
  import type { ConversionChoice } from '$shared/types/converter';
  import { uiStore } from '../../state/uiStore.svelte';
  import { t } from '../../i18n';
  import Button from '../Common/Button.svelte';
  import Checkbox from '../Common/Checkbox.svelte';

  const dialog = $derived(uiStore.dialogData);
  let remember = $state(false);
  let resolved = false;

  function choose(action: ConversionChoice) {
    if (resolved || !dialog?.conversionChoice) return;
    resolved = true;
    dialog.conversionChoice(action, remember);
    uiStore.closeDialog();
  }
</script>

<div class="choices">
  {#if dialog.canPause}
    <Button variant="ghost" colorMode="accent" icon="Pause" onclick={() => choose('pauseConversion')}>
      {t(dialog.starting ? (dialog.song ? 'converter.waitIdle' : 'converter.pauseLive')
        : dialog.song ? 'converter.pausePlay' : 'converter.pauseLive')}
    </Button>
  {/if}
  <Button variant="ghost" icon="Play" onclick={() => choose('keepConverting')}>
    {t(dialog.starting ? 'converter.alongside' : dialog.song ? 'converter.keepPlay' : 'converter.keepLive')}
  </Button>
  {#if !dialog.starting && dialog.canCancel !== false}
    <Button variant="ghost" icon="Stop" onclick={() => choose('stopConversion')}>
      {t(dialog.song ? 'converter.stopPlay' : 'converter.stopLive')}
    </Button>
  {/if}
</div>
<Checkbox label={t('converter.remember')} bind:checked={remember} />

<style>
  .choices { display: flex; align-items: flex-start; flex-direction: column; gap: 4px; margin: 0 0 16px -8px; }
</style>
