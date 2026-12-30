<script lang="ts">
  import { onMount } from 'svelte';
  import type { InstrumentPageConfig, KeyPagesConfig } from '../../../../shared/types/games';
  import type { KeyPageState } from '../../../../shared/types/ipc';
  import { api } from '../../backend';
  import { playbackStore } from '../../state/playbackStore.svelte';
  import { notificationCenter } from '../../ui/notificationCenter.svelte';
  import { pianoRange } from '../../utils/instrumentKeyboard';
  import { tooltip } from '../../actions/tooltip';
  import { t } from '../../i18n';

  let {
    instrumentId,
    pages,
    defaultPage = 0,
    keyPages,
    activePage = $bindable<number | null>(null),
  }: {
    instrumentId: string;
    pages: InstrumentPageConfig[];
    defaultPage?: number;
    keyPages: KeyPagesConfig;
    activePage?: number | null;
  } = $props();

  let pageState = $state<KeyPageState>({
    page: null,
    busy: false,
    error: null,
  });
  let loaded = $state(false);
  let pending = $state(false);
  let revision = 0;
  let lastError: string | null = null;

  const locked = $derived(!loaded || pending || pageState.busy || playbackStore.isPlaying);
  const currentPage = $derived(
    pageState.page !== null && pageState.page >= 0 && pageState.page < pages.length
      ? pageState.page
      : null,
  );
  const effectivePage = $derived(currentPage ?? Math.min(Math.max(0, defaultPage), Math.max(0, pages.length - 1)));
  const pageSlots = $derived(pages.map((page, index) => page.slot ?? index));
  const pageRanges = $derived(
    pages.map(page => pianoRange(page.keys.flat().filter((pitch): pitch is number => pitch !== null))),
  );
  const prevKey = $derived(keyPages.pageKeys?.[0]?.trim() || '');
  const nextKey = $derived(keyPages.pageKeys?.[1]?.trim() || '');
  const cycleKey = $derived(keyPages.cycleKey?.trim() || '');
  const wraps = $derived(Boolean(keyPages.wrap || (!keyPages.pageKeys?.length && cycleKey)));

  function receiveState(state: KeyPageState) {
    pageState = state;
    loaded = true;
    activePage = state.page ?? Math.min(Math.max(0, defaultPage), Math.max(0, pages.length - 1));
    if (state.error && state.error !== lastError) {
      notificationCenter.error(t('instrument.keyPageError'), state.error);
    }
    lastError = state.error;
  }

  async function refreshState() {
    const beforeRead = revision;
    try {
      const state = await api.playback.getKeyPageState();
      if (revision === beforeRead) receiveState(state);
    } catch (error) {
      if (revision === beforeRead) {
        loaded = true;
        activePage = Math.min(Math.max(0, defaultPage), Math.max(0, pages.length - 1));
        notificationCenter.error(t('instrument.keyPageError'), String(error));
      }
    }
  }

  onMount(() => {
    let disposed = false;
    const unsubscribe = api.playback.onKeyPageState(state => {
      revision++;
      if (!disposed) receiveState(state);
    });
    return () => {
      disposed = true;
      unsubscribe();
    };
  });

  $effect(() => {
    instrumentId;
    pages.length;
    defaultPage;
    revision++;
    void refreshState();
  });

  export async function selectPage(nextPage: number, send = false): Promise<boolean> {
    if (locked || !Number.isInteger(nextPage) || nextPage < 0 || nextPage >= pages.length) {
      return false;
    }
    pending = true;
    try {
      await api.playback.setKeyPage(nextPage, send);
      const beforeRead = revision;
      const state = await api.playback.getKeyPageState();
      if (revision === beforeRead) receiveState(state);
      return true;
    } catch (error) {
      notificationCenter.error(t('instrument.keyPageError'), String(error));
      return false;
    } finally {
      pending = false;
    }
  }

  export function stepPage(delta: -1 | 1): boolean {
    if (locked || pages.length <= 1) return false;
    const next = wraps
      ? (effectivePage + delta + pages.length) % pages.length
      : Math.max(0, Math.min(pages.length - 1, effectivePage + delta));
    if (next === effectivePage && currentPage !== null) return false;
    void selectPage(next, false);
    return true;
  }
</script>

<div class="key-page-bar" role="group" aria-label={t('instrument.keyPages')}>
  {#if prevKey}
    <button
      type="button"
      class="key-page-nav theme-ghost-button"
      disabled={locked || (!wraps && currentPage !== null && effectivePage <= 0)}
      {@attach tooltip(() => t('instrument.keyPagePreviousKey', { key: prevKey.toUpperCase() }))}
      onclick={() => stepPage(-1)}
    >
      <kbd class="key-page-cap">{prevKey.toUpperCase()}</kbd>
      <span>{t('instrument.keyPagePrevious')}</span>
    </button>
  {/if}

  <div class="key-page-tabs" role="tablist" aria-label={t('instrument.keyPages')}>
    {#each pages as page, index (page.id)}
      {const slot = $derived(pageSlots[index])}
      {const directKey = $derived(keyPages.mode !== 'relative' ? keyPages.directKeys?.[slot] : undefined)}
      {const selected = $derived(currentPage === index)}
      <button
        type="button"
        role="tab"
        class={['key-page-tab', { active: selected }]}
        aria-selected={selected}
        disabled={locked}
        {@attach tooltip(() => t('instrument.keyPageSyncHint'))}
        onclick={() => selectPage(index, false)}
      >
        {#if directKey}
          <kbd class="key-page-cap">{directKey.toUpperCase()}</kbd>
        {:else}
          <span class="key-page-name">{page.name}</span>
        {/if}
        {#if pageRanges[index]}
          <span class="key-page-range">{pageRanges[index]}</span>
        {/if}
      </button>
    {/each}
  </div>

  {#if nextKey}
    <button
      type="button"
      class="key-page-nav theme-ghost-button"
      disabled={locked || (!wraps && currentPage !== null && effectivePage >= pages.length - 1)}
      {@attach tooltip(() => t('instrument.keyPageNextKey', { key: nextKey.toUpperCase() }))}
      onclick={() => stepPage(1)}
    >
      <span>{t('instrument.keyPageNext')}</span>
      <kbd class="key-page-cap">{nextKey.toUpperCase()}</kbd>
    </button>
  {:else if cycleKey}
    <button
      type="button"
      class="key-page-nav theme-ghost-button"
      disabled={locked || pages.length <= 1}
      {@attach tooltip(() => t('instrument.keyPageCycleKey', { key: cycleKey.toUpperCase() }))}
      onclick={() => stepPage(1)}
    >
      <span>{t('instrument.keyPageCycle')}</span>
      <kbd class="key-page-cap">{cycleKey.toUpperCase()}</kbd>
    </button>
  {/if}

  {#if loaded && currentPage === null}
    <span class="key-page-unknown">{t('instrument.keyPageUnknown')}</span>
  {/if}
</div>

<style>
  .key-page-bar {
    display: flex;
    align-items: center;
    justify-content: center;
    flex-wrap: wrap;
    gap: 8px;
    padding: 2px 4px;
  }

  .key-page-nav {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 8px;
    font-size: 12px;
    font-weight: 500;
  }

  .key-page-tabs {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .key-page-tab {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 10px 0 6px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-secondary);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: background var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast);
  }

  .key-page-tab:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--text-primary);
    border-color: var(--border-medium);
  }

  .key-page-tab.active {
    background: color-mix(in srgb, var(--accent) 16%, var(--bg-secondary));
    border-color: var(--accent);
    color: var(--text-primary);
    font-weight: 600;
  }

  .key-page-tab:disabled {
    cursor: default;
    opacity: 0.72;
  }

  .key-page-tab:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .key-page-cap {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 20px;
    height: 18px;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--control-fill-hover);
    color: var(--text-primary);
    border: 1px solid var(--border-medium);
    font-family: inherit;
    font-size: 10.5px;
    font-weight: 700;
    line-height: 1;
  }

  .key-page-tab.active .key-page-cap {
    background: var(--accent);
    border-color: var(--accent);
    color: #ffffff;
  }

  .key-page-range {
    font-size: 11.5px;
    letter-spacing: 0.01em;
    white-space: nowrap;
  }

  .key-page-name {
    padding-left: 4px;
    font-weight: 600;
    white-space: nowrap;
  }

  .key-page-unknown {
    font-size: 11px;
    color: var(--text-warning, #f59e0b);
    font-weight: 500;
  }

  @media (prefers-reduced-motion: reduce) {
    .key-page-tab {
      transition: none;
    }
  }
</style>
