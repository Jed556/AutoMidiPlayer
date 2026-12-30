<script lang="ts">
  import { onMount } from 'svelte';
  import { prefersReducedMotion } from 'svelte/motion';
  import { fade } from 'svelte/transition';
  import type { SystemSnapshot } from '$shared/types/system';
  import { api } from '../../backend';
  import { animationStore } from '../../state/animationStore.svelte';
  import { gameStore } from '../../state/gameStore.svelte';
  import { midiInputStore } from '../../state/midiInputStore.svelte';
  import { settingsStore } from '../../state/settingsStore.svelte';
  import { t } from '../../i18n';
  import Button from '../Common/Button.svelte';
  import WrappingText from '../Common/WrappingText.svelte';
  import SettingsGroup from './SettingsGroup.svelte';
  import { pollSystemSnapshot, systemInfoRows, systemInfoSummaries } from './systemInfo';

  let panel: HTMLDivElement;
  let snapshot = $state<SystemSnapshot | null>(null);
  let failed = $state(false);
  let retry: (() => void) | undefined;
  let rows = $derived(systemInfoRows(snapshot, failed, gameStore.activeGame, midiInputStore.state, t));
  let inView = $state(false);
  let summaryIndex = $state(0);
  const summaries = $derived(systemInfoSummaries(rows));
  const fadeMs = $derived(prefersReducedMotion.current ? 0 : animationStore.durationMs / 2);
  const summaryText = $derived(failed ? t('systemInfo.refreshFailed') : !snapshot ? t('systemInfo.checking')
    : summaries[fadeMs ? summaryIndex : 0] ?? summaries[0]);
  // Keep the reading interval independent of the one-second snapshot refresh.
  const rotate = $derived(inView && !!snapshot && !failed && !settingsStore.isSystemInfoExpanded);
  $effect(() => {
    if (!rotate || !fadeMs) return;
    const timer = window.setInterval(() => {
      if (!document.hidden) summaryIndex = (summaryIndex + 1) % summaries.length;
    }, 4000 + 2 * fadeMs);
    return () => window.clearInterval(timer);
  });

  onMount(() => {
    const poller = pollSystemSnapshot(() => api.system.getSnapshot(), value => {
      snapshot = value;
      failed = false;
    }, () => { failed = true; }, {
      document, window,
      setInterval: (callback, ms) => window.setInterval(callback, ms),
      clearInterval: timer => window.clearInterval(timer as number),
    });
    retry = () => poller.refresh();
    const observer = new IntersectionObserver(entries => {
      inView = entries.at(-1)!.isIntersecting;
      poller.setInView(inView);
    });
    observer.observe(panel);
    return () => { observer.disconnect(); retry = undefined; poller.stop(); };
  });
</script>

<div bind:this={panel} class="system-info">
  <SettingsGroup title={t('systemInfo.title')} bind:expanded={settingsStore.isSystemInfoExpanded}>
    {#snippet summary()}
      <span class="summary-text">
        {#key summaryText}
          <span in:fade={{ duration: fadeMs, delay: fadeMs }} out:fade={{ duration: fadeMs }}>{summaryText}</span>
        {/key}
      </span>
    {/snippet}

    <div class="details">
      <dl class="info-grid environment">
        {#each rows.environment as row (row.id)}
          <div class="info-row" data-system-row={row.id}>
            <dt><WrappingText text={row.label} /></dt>
            <dd><WrappingText text={row.value} /></dd>
          </div>
        {/each}
      </dl>
      <dl class="info-grid services">
        {#each rows.services as row (row.id)}
          <div class="info-row" data-system-row={row.id} title={row.detail || undefined}>
            <dt><WrappingText text={row.label} /></dt>
            <dd>
              <span class="indicator {row.tone}" aria-hidden="true"></span>
              <span class="value">
                <WrappingText text={row.value} />
                {#if row.status}<span class="status"><WrappingText text={row.status} /></span>{/if}
                {#if row.detail}<span class="error-detail"><WrappingText text={row.detail} /></span>{/if}
              </span>
            </dd>
          </div>
        {/each}
      </dl>
      {#if failed}
        <div class="refresh-error" role="status">
          <WrappingText text={t('systemInfo.refreshFailed')} />
          <Button variant="ghost" size="sm" onclick={() => retry?.()}>{t('systemInfo.retry')}</Button>
        </div>
      {/if}
    </div>
  </SettingsGroup>
</div>

<style>
  .system-info { container-type: inline-size; }
  .summary-text { display: grid; grid-template-columns: minmax(0, 1fr); }
  .summary-text > span { grid-area: 1 / 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .details { padding: 8px 14px 14px; }
  .info-grid { display: grid; grid-template-columns: minmax(0, 1fr); gap: 16px 24px; margin: 0; }
  .services { border-top: 1px solid var(--border-subtle); margin-top: 16px; padding-top: 16px; }
  .info-row { min-width: 0; }
  dt { color: var(--text-secondary); font-size: 12px; line-height: 1.4; margin-bottom: 4px; }
  dd { display: flex; align-items: baseline; gap: 7px; margin: 0; color: var(--text-primary); font-size: 13px; line-height: 1.5; overflow-wrap: anywhere; }
  .value { min-width: 0; }
  .status { display: block; color: var(--text-secondary); font-size: 12px; }
  .indicator { width: 6px; height: 6px; border-radius: 50%; flex: 0 0 6px; align-self: flex-start; margin-top: 7px; background: var(--text-tertiary); }
  .indicator.good { background: var(--status-success); }
  .indicator.warning { background: var(--warning-color); }
  .error-detail { display: block; color: var(--text-secondary); font-size: 12px; line-height: 1.4; margin-top: 4px; overflow-wrap: anywhere; }
  .refresh-error { display: flex; align-items: center; flex-wrap: wrap; gap: 4px 8px; margin-top: 12px; font-size: 12px; color: var(--text-secondary); }
  @container (min-width: 528px) { .info-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
</style>
