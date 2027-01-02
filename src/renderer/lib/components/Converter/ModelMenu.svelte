<script lang="ts">
  import { untrack } from 'svelte';
  import type { ModelChoice } from '$shared/types/converter';
  import { converterStore as converter } from '../../state/converterStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import { addCustom, confirmProvider, deleteDownload, unlinkSource } from './modelDialogs';
  import PublishedSources from './PublishedSources.svelte';
  import PickerLabel from './PickerLabel.svelte';
  import { t } from '../../i18n';
  import Dropdown, { type DropdownOption } from '../Common/Dropdown.svelte';
  import { modelSize } from './presentation';

  let { rollWidth }: { rollWidth: number } = $props();
  const catalog = $derived(converter.catalog);
  const current = $derived(converter.selected);
  const busy = $derived(converter.changingJob || (!!converter.operation && !converter.canPark));
  const check = $derived(catalog?.check);

  $effect(() => {
    const link = uiStore.pendingDeepLink;
    if (!link || link.kind === 'addSource' || uiStore.activeTab !== 'converter' || uiStore.activeDialog ||
        !catalog || converter.deviceNoticeVisible || converter.changingModels || converter.deletingModels) return;
    untrack(() => void uiStore.handleDeepLink(link, async () => {
      if (!converter.selectLinkedModel(link) && link.kind === 'addModel') await addCustom(link);
    }));
  });

  async function manageSources() {
    await uiStore.showActionDialog({
      title: t('converter.manageSources'), icon: 'Globe', content: PublishedSources,
    });
  }

  function row(choice: ModelChoice): DropdownOption {
    const { entry, installed } = choice;
    const inUse = choice.inUse || converter.operation?.modelId === entry.id;
    const local = choice.local;
    if (local) {
      const source = local.endpoint ? t('converter.localApi') : t('converter.local');
      const status = local.requiresApproval ? t('converter.connect') : !local.available ? t('converter.offline')
        : inUse ? t('converter.inUse') : local.endpoint
          ? t(entry.capabilities.progressive ? 'converter.progressive' : 'converter.finalOnly')
          : modelSize(entry.bytes);
      return {
        value: entry.id, label: entry.name,
        description: [t('settings.sourceCustom'), source, local.name !== entry.name ? local.name : '', status].filter(Boolean).join(' · '),
        actionIcon: inUse || converter.changingModels ? undefined : 'Dismiss',
        actionTitle: t('converter.unlinkTitle', { name: local.name }),
        onaction: () => void unlinkSource(local),
      };
    }
    const publisher = choice.published;
    const sourceError = publisher ? converter.publishedSources.get(publisher.source)?.error : choice.official?.error;
    const origin = t(choice.official ? 'settings.sourceOfficial' : 'settings.sourceCustom');
    if (publisher?.endpoint) {
      const mode = publisher.error ? t('converter.offline')
        : t(entry.capabilities.progressive ? 'converter.progressive' : 'converter.finalOnly');
      return {
        value: entry.id, label: entry.name, icon: 'Globe',
        description: [origin, t('converter.hosted'), new URL(publisher.endpoint).host, mode,
          sourceError && t('converter.savedCatalog')].filter(Boolean).join(' · '),
      };
    }
    const status = inUse ? t('converter.inUse') : installed?.managed ? t('converter.installed') : t('converter.local');
    const deletable = installed?.managed && !inUse;
    const verifying = choice.localCandidate && converter.checkingLocal;
    return {
      value: entry.id,
      label: entry.name,
      description: verifying ? t('converter.verifying') : [
        origin, !installed && t('converter.onDevice'), modelSize(installed?.model.bytes ?? choice.downloadBytes ?? entry.bytes),
        installed ? status : '', publisher?.name, sourceError && t('converter.savedCatalog'),
      ].filter(Boolean).join(' · '),
      actionIcon: busy || verifying ? undefined : !installed ? 'ArrowDownload' : deletable ? 'Delete' : undefined,
      actionTitle: t(installed ? 'converter.remove' : 'converter.download', { model: entry.name }),
      onaction: () => installed ? void deleteDownload(choice) : void converter.run('download', choice),
    };
  }

  const options = $derived.by((): DropdownOption[] => {
    if (!catalog) return [];
    const choices = converter.visibleModels.map(row);
    for (const { entry, update, downloadBytes } of converter.visibleModels) {
      if (update) choices.push({
        value: 'update-' + entry.id, icon: 'ArrowDownload', disabled: busy,
        label: t('converter.update', { model: entry.name, size: modelSize(downloadBytes ?? entry.bytes) }),
      });
    }
    choices.push({
      value: 'add-custom', icon: 'Add', label: t('converter.addCustom'), disabled: converter.changingModels,
    });
    choices.push({ value: 'manage-models', icon: 'Settings', label: t('converter.manageModels') });
    if (catalog.sources?.length) {
      const issue = catalog.sources.find(s => s.error);
      choices.push({
        value: 'manage-sources', icon: 'Globe', label: t('converter.manageSources'),
        description: issue ? t(issue.count ? 'converter.cachedSource' : 'converter.checkFailed') : undefined,
      });
    }
    choices.push({
      value: 'refresh', icon: 'ArrowSync', disabled: converter.refreshing || converter.scanning,
      label: t(converter.refreshing || converter.scanning ? 'converter.refreshing' : 'converter.refresh'),
      description: check?.error ? t('converter.savedCatalog') : t('converter.catalog', { version: catalog.version }),
    });
    return choices;
  });

  function choose(value: string) {
    if (value === 'refresh') void converter.refresh(true);
    else if (value === 'add-custom') void addCustom();
    else if (value === 'manage-models') converter.openModelSettings();
    else if (value === 'manage-sources') void manageSources();
    else if (value.startsWith('update-')) {
      const model = converter.visibleModels.find(m => m.entry.id === value.slice(7));
      if (model) void converter.run('download', model);
    } else {
      converter.chooseModel(value);
      void confirmProvider(converter.selected);
    }
  }
</script>

<div class="models">
  {#key catalog}
    <Dropdown variant="ghost" placement="top" align="left"
      {options} value={converter.selectedModel} disabled={!catalog}
      title={current?.published?.endpoint ?? current?.local?.endpoint ?? t('converter.selectModel')} ariaLabel={t('converter.models')} onchange={choose}>
      <PickerLabel {rollWidth} icon={current?.published?.endpoint ? 'Globe' : 'SparkCube'}
        prefix={t(current?.published?.endpoint ? 'converter.hosted' : 'converter.models')}
        value={current?.entry.name ?? (catalog && !converter.visibleModels.length ? t('converter.noVisibleModels')
          : /^(local|published):/.test(converter.selectedModel) ? t('converter.offline') : '…')} />
    </Dropdown>
  {/key}
</div>

<style>
  .models { display: flex; align-items: center; min-width: 0; flex: 0 1 auto; max-width: 55%; }
  .models :global(.fluent-dropdown.variant-ghost) { align-self: center; }
  .models :global(.fluent-dropdown.variant-ghost .dropdown-trigger) { min-height: 32px; }
</style>
