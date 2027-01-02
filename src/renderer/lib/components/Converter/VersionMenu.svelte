<script lang="ts">
  import type { ConversionVersion, Draft } from '$shared/types/converter';
  import { t } from '../../i18n';
  import { converterStore as converter } from '../../state/converterStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import Dropdown from '../Common/Dropdown.svelte';
  import PickerLabel from './PickerLabel.svelte';
  import PickerOption from './PickerOption.svelte';
  import VersionNameInput from './VersionNameInput.svelte';
  import { versionDetails, versionLabel, versionName } from './presentation';

  let { draft, version, rollWidth }: { draft: Draft; version: ConversionVersion; rollWidth: number } = $props();

  const options = $derived(draft.versions.map(v => {
    const active = converter.operation?.versionId === v.id;
    return {
      value: v.id, label: versionLabel(v, t), version: v,
      description: versionDetails(v, active ? converter.operationLabel : undefined, t),
      canRemove: !active && !converter.review.saving,
    };
  }).reverse());

  async function rename(draftId: string, item: ConversionVersion) {
    const edit = $state({ value: versionName(item, t), automatic: t('converter.version', { number: item.number }) });
    const dialog = {
      title: t('converter.renameVersion'), icon: 'Edit', content: VersionNameInput, edit, dialogMaxWidth: 380,
      confirmButton: { text: t('dialogs.save') },
      cancelButton: { text: t('dialogs.cancel') },
    };
    if (await uiStore.showActionDialog(dialog) !== 'Confirmed') return;
    const trimmed = edit.value.trim();
    const name = trimmed === edit.automatic ? '' : trimmed;
    if (name !== (item.customName ?? '')) await converter.renameVersion(draftId, item.id, name);
  }

  async function remove(draftId: string, item: ConversionVersion) {
    const choice = await uiStore.showActionDialog({
      title: t('converter.removeVersionTitle', { name: versionName(item, t) }),
      body: t('converter.removeVersionBody') + (item.remote &&
        ['unknown', 'paused', 'pending', 'interrupted', 'incomplete'].includes(item.status) ? ' ' + t('converter.forgetRemote') : ''),
      icon: 'Delete', iconColor: 'var(--status-error)',
      confirmButton: { variant: 'danger', text: t('converter.removeVersion') },
      cancelButton: { variant: 'secondary', text: t('dialogs.cancel') },
    });
    if (choice === 'Confirmed') await converter.removeVersion(draftId, item.id);
  }
</script>

<div class="versions">
  <Dropdown variant="ghost" portalMenu placement="top" width="100%" disabled={!!uiStore.activeDialog}
    title={versionName(version, t)} ariaLabel={t('converter.versions')} value={version.id} {options}
    onchange={(id) => converter.select(draft, id)}>
    <PickerLabel {rollWidth} icon="History24" value={versionName(version, t)}
      suffix={'· ' + (version.model ? version.name : t('converter.combined'))} />
    {#snippet itemSnippet(opt)}
      <PickerOption label={opt.label} description={opt.description} removeTitle={t('converter.removeVersion')}
        onrename={() => rename(draft.id, opt.version)}
        onremove={opt.canRemove ? () => remove(draft.id, opt.version) : undefined} />
    {/snippet}
  </Dropdown>
</div>

<style>
  .versions { display: flex; align-items: center; flex: none; margin-inline-start: 6px; min-width: 0; max-width: min(235px, 34%); }
  .versions :global(.fluent-dropdown.variant-ghost .dropdown-trigger) { min-height: 32px; }
</style>
