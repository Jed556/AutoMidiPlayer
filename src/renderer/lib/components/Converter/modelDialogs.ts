import type { ModelLink } from '$shared/types/ipc';
import type { ModelChoice, PublishedSource, LocalAddon } from '$shared/types/converter';
import { converterStore as converter } from '../../state/converterStore.svelte';
import { uiStore } from '../../state/uiStore.svelte';
import { notificationCenter } from '../../ui/notificationCenter.svelte';
import { t } from '../../i18n';
import AddModel from './AddModel.svelte';
import { modelSize } from './presentation';

export async function confirmProvider(choice?: ModelChoice) {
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

export async function addCustom(modelLink?: ModelLink) {
  if (uiStore.activeDialog || converter.changingModels) return;
  const dialog = {
    title: t('converter.addCustom'), icon: 'Layer', content: AddModel, modelLink,
    cancelButton: { text: t('dialogs.cancel'), variant: 'ghost' as const },
  };
  const outcome = await uiStore.showActionDialog(dialog);
  if (!modelLink && outcome === 'Confirmed') await confirmProvider(converter.selected);
}

export async function deleteDownload(choice: ModelChoice) {
  const model = choice.installed?.model;
  if (!model || converter.changingJob || (converter.operation && !converter.canPark) || choice.inUse || !choice.installed?.managed) return;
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

export async function unlinkSource(source: PublishedSource | LocalAddon) {
  const published = 'url' in source;
  if (converter.sourceInUse(source.source) || converter.changingModels) return;
  const outcome = await uiStore.showActionDialog({
    title: t('converter.unlinkTitle', { name: source.name }),
    body: published ? t('converter.removeCatalogBody', { count: source.count })
      : t('converter.unlinkBody', { count: source.count }),
    icon: 'Dismiss',
    confirmButton: { text: t(published ? 'converter.removeSource' : 'converter.unlink'), variant: 'danger' },
    cancelButton: { text: t('dialogs.cancel'), variant: 'ghost' },
  });
  if (outcome !== 'Confirmed' || converter.sourceInUse(source.source)) return;
  try {
    await converter.changeModel({ kind: 'remove', source: source.source });
  } catch (error) { notificationCenter.error(t('nav.converter'), String(error)); }
}
