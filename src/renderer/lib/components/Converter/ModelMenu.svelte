<script lang="ts">
  import { untrack } from 'svelte';
  import type { ModelLink } from '$shared/types/ipc';
  import type { ModelChoice } from '$shared/types/converter';
  import { converterStore as converter } from '../../state/converterStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import { notificationCenter } from '../../ui/notificationCenter.svelte';
  import AddModel from './AddModel.svelte';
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

  async function confirmProvider(choice?: ModelChoice) {
    const local = choice?.local;
    if (!local?.requiresApproval || !local.endpoint || converter.changingModels) return;
    const outcome = await uiStore.showActionDialog({
      title: t('converter.trustTitle', { name: local.name }),
      body: t('converter.trustBody', { address: local.endpoint }),
      icon: 'PlugConnected',
      confirmButton: { text: t('converter.connect'), variant: 'ghost' },
      cancelButton: { text: t('dialogs.cancel'), variant: 'ghost' },
    });
    if (outcome !== 'Confirmed') return;
    try {
      await converter.changeModel({ kind: 'approve', source: local.source, endpoint: local.endpoint });
    } catch (error) { notificationCenter.error(t('nav.converter'), String(error)); }
  }

  async function addCustom(modelLink?: ModelLink) {
    const dialog = {
      title: t('converter.addCustom'), icon: 'Layer', content: AddModel, modelLink,
      cancelButton: { text: t('dialogs.cancel'), variant: 'ghost' as const },
    };
    const outcome = await uiStore.showActionDialog(dialog);
    if (!modelLink && outcome === 'Confirmed') await confirmProvider(converter.selected);
  }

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

  async function unlink(choice: ModelChoice) {
    const local = choice.local;
    if (!local || choice.inUse || converter.changingModels) return;
    const outcome = await uiStore.showActionDialog({
      title: t('converter.unlinkTitle', { name: local.name }),
      body: t('converter.unlinkBody', { count: local.count }),
      icon: 'Dismiss',
      confirmButton: { text: t('converter.unlink'), variant: 'ghost' },
      cancelButton: { text: t('dialogs.cancel'), variant: 'ghost' },
    });
    if (outcome !== 'Confirmed') return;
    try {
      await converter.changeModel({ kind: 'remove', source: local.source });
    } catch (error) { notificationCenter.error(t('nav.converter'), String(error)); }
  }

  async function remove(choice: ModelChoice) {
    const model = choice.installed?.model;
    if (!model || busy || choice.inUse || !choice.installed?.managed) return;
    const outcome = await uiStore.showActionDialog({
      title: t('converter.deleteTitle', { model: model.name }),
      body: t('converter.deleteBody', { size: modelSize(model.bytes) }),
      icon: 'Delete',
      iconColor: 'var(--status-error)',
      confirmButton: { text: t('studio.deleteMarker'), variant: 'danger' },
      cancelButton: { text: t('dialogs.cancel'), variant: 'secondary' },
    });
    if (outcome === 'Confirmed') void converter.run('delete', choice);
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
        description: [source, local.name !== entry.name ? local.name : '', status].filter(Boolean).join(' · '),
        actionIcon: inUse || converter.changingModels ? undefined : 'Dismiss',
        actionTitle: t('converter.unlinkTitle', { name: local.name }),
        onaction: () => void unlink(choice),
      };
    }
    const publisher = choice.published;
    if (publisher?.endpoint) {
      const mode = publisher.error ? t('converter.offline')
        : t(entry.capabilities.progressive ? 'converter.progressive' : 'converter.finalOnly');
      return {
        value: entry.id, label: entry.name, icon: 'Globe',
        description: [t('converter.hosted'), new URL(publisher.endpoint).host, mode].join(' · '),
      };
    }
    const status = inUse ? t('converter.inUse') : installed?.managed ? t('converter.installed') : t('converter.local');
    const deletable = installed?.managed && !inUse;
    const verifying = choice.localCandidate && converter.checkingLocal;
    return {
      value: entry.id,
      label: entry.name,
      description: verifying ? t('converter.verifying') : [
        t('converter.onDevice'), modelSize(installed?.model.bytes ?? choice.downloadBytes ?? entry.bytes),
        installed ? status : '', publisher?.name,
      ].filter(Boolean).join(' · '),
      actionIcon: busy || verifying ? undefined : !installed ? 'ArrowDownload' : deletable ? 'Delete' : undefined,
      actionTitle: t(installed ? 'converter.remove' : 'converter.download', { model: entry.name }),
      onaction: () => installed ? void remove(choice) : void converter.run('download', choice),
    };
  }

  const options = $derived.by((): DropdownOption[] => {
    if (!catalog) return [];
    const choices = catalog.choices.filter(choice => !choice.local && !choice.published).map(row);
    for (const { entry, update, downloadBytes } of catalog.choices) {
      if (update) choices.push({
        value: 'update-' + entry.id, icon: 'ArrowDownload', disabled: busy,
        label: t('converter.update', { model: entry.name, size: modelSize(downloadBytes ?? entry.bytes) }),
      });
    }
    choices.push({
      value: 'add-custom', icon: 'Add', label: t('converter.addCustom'), disabled: converter.changingModels,
    });
    if (catalog.sources?.length) {
      const issue = catalog.sources.find(s => s.error);
      choices.push({
        value: 'manage-sources', icon: 'Globe', label: t('converter.manageSources'),
        description: issue ? t(issue.count ? 'converter.cachedSource' : 'converter.checkFailed') : undefined,
      });
    }
    choices.push(...catalog.choices.filter(choice => choice.local || choice.published).map(row));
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
    else if (value === 'manage-sources') void manageSources();
    else if (value.startsWith('update-')) {
      const model = catalog?.choices.find(m => m.entry.id === value.slice(7));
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
      <PickerLabel {rollWidth} icon={current?.published?.endpoint ? 'Globe' : 'Layer'}
        prefix={t(current?.published?.endpoint ? 'converter.hosted' : 'converter.models')}
        value={current?.entry.name ?? (/^(local|published):/.test(converter.selectedModel) ? t('converter.offline') : '…')} />
    </Dropdown>
  {/key}
</div>

<style>
  .models { display: flex; align-items: center; min-width: 0; flex: 0 1 auto; max-width: 55%; }
  .models :global(.fluent-dropdown.variant-ghost) { align-self: center; }
  .models :global(.fluent-dropdown.variant-ghost .dropdown-trigger) { min-height: 32px; }
</style>
