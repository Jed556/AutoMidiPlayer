<script lang="ts">
  import type { UploadOffer } from '$shared/types/converter';
  import { uiStore } from '../../state/uiStore.svelte';
  import { t } from '../../i18n';

  const offer = uiStore.dialogData.uploadOffer as Omit<UploadOffer, 'token' | 'draftId'>;
  const host = new URL(offer.endpoint).host;
</script>

<div class="upload">
  <p>{t('converter.uploadHint')}</p>
  <dl>
    <dt>{t('converter.recording')}</dt><dd><bdi>{offer.recording}</bdi></dd>
    <dt>{t('converter.hostModel')}</dt><dd><bdi>{offer.model}</bdi></dd>
    <dt>{t('converter.provider')}</dt><dd><bdi>{offer.provider}</bdi></dd>
    <dt>{t('converter.destination')}</dt>
    <dd dir="ltr"><strong>{host}</strong><small>{offer.endpoint}</small></dd>
  </dl>
  {#if offer.privacy}<p><strong>{t('converter.privacy')}</strong><bdi>{offer.privacy}</bdi></p>{/if}
  {#if offer.retention}<p><strong>{t('converter.retention')}</strong><bdi>{offer.retention}</bdi></p>{/if}
  {#if !offer.privacy && !offer.retention}<p>{t('converter.noTerms')}</p>{/if}
</div>

<style>
  .upload { display: grid; gap: 12px; font-size: 13px; line-height: 1.5; overflow-wrap: anywhere; }
  dl { display: grid; grid-template-columns: minmax(0, max-content) minmax(0, 1fr); gap: 7px 16px; margin: 0; }
  dd, p { margin: 0; }
  dt, p, small { color: var(--text-secondary); }
  strong, small { display: block; }
  strong { font-weight: 600; color: var(--text-primary); }
  small { font-size: 12px; }
  @media (max-width: 450px) { dl { grid-template-columns: 1fr; gap: 2px; } dd { margin-bottom: 4px; } }
</style>
