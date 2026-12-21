import { api, isTauri } from '../backend';
import { t } from '../i18n';
import { notificationCenter } from '../ui/notificationCenter.svelte';

export async function openExternalLink(event: MouseEvent & { currentTarget: HTMLAnchorElement }) {
  if (!isTauri) return;
  event.preventDefault();
  const { href, protocol } = event.currentTarget;
  if (protocol !== 'https:' && protocol !== 'http:') return;
  try {
    await api.settings.openUrl(href);
  } catch (error) {
    notificationCenter.error(t('common.error'), String(error));
  }
}
