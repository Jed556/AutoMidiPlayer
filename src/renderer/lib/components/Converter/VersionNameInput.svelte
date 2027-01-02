<script lang="ts">
  import { onMount } from 'svelte';
  import { t } from '../../i18n';
  import { uiStore } from '../../state/uiStore.svelte';

  const dialog = uiStore.dialogData;
  const edit = dialog.edit as { value: string; automatic: string };
  let input: HTMLInputElement;

  onMount(() => {
    input.focus();
    input.select();
  });

  function confirm(event: KeyboardEvent) {
    if (event.key !== 'Enter' || event.isComposing) return;
    event.preventDefault();
    event.stopPropagation();
    dialog._resolve('Confirmed');
    uiStore.closeDialog();
  }
</script>

<input type="text" bind:this={input} bind:value={edit.value} maxlength="100" placeholder={edit.automatic}
  aria-label={t('converter.renameVersion')} aria-describedby="version-name-hint" onkeydown={confirm} />
<p id="version-name-hint">{t('converter.versionNameHint', { name: edit.automatic })}</p>

<style>
  input { box-sizing: border-box; width: 100%; height: 34px; padding: 6px 10px; font: inherit; font-size: 13px;
    border: none; border-radius: var(--radius-sm); color: var(--text-primary); background: var(--bg-tertiary); }
  input:focus { outline: 2px solid var(--accent); outline-offset: 2px; background: var(--control-fill-hover); }
  p { margin: 9px 0 0; font-size: 12px; color: var(--text-secondary); }
</style>
