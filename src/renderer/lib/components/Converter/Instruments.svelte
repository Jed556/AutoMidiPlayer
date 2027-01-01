<script lang="ts">
  import { t } from '../../i18n';
  import { converterStore as converter } from '../../state/converterStore.svelte';
  import type { RollTrack } from '../../utils/noteIndex';
  import Button from '../Common/Button.svelte';
  import Checkbox from '../Common/Checkbox.svelte';
  import CustomScrollViewer from '../Common/CustomScrollViewer.svelte';
  import SearchBox from '../Common/SearchBox.svelte';
  import SidebarPanels from '../Sidebar/SidebarPanels.svelte';
  import SlidingTabs from '../Common/SlidingTabs.svelte';
  import ToggleSwitch from '../Common/ToggleSwitch.svelte';
  import { instrumentName } from './presentation';
  import TrackReview from './TrackReview.svelte';

  let { tracks, hasNotes, highlight = $bindable(null) }: {
    tracks: RollTrack[];
    hasNotes: boolean;
    highlight?: number | null;
  } = $props();
  let filter = $state('');
  const tabs = $derived([
    { id: 'tracks', label: t('studio.tracks'), icon: 'Layer' },
    { id: 'targets', label: t('converter.targets'), icon: 'MusicNote2' },
  ]);
  const versionId = $derived(converter.version?.id);
  // Restoring a score clears its note arrays before the saved or live snapshot arrives.
  // Keep the tabs in place through that gap, even when switching between versions.
  const restoringNotes = $derived.by(() => {
    const version = converter.version;
    if (hasNotes || !version) return 0;
    if (converter.operationMatchesSelection && converter.operation?.live) {
      return converter.operation.live.notes;
    }
    if (converter.result || converter.error) return 0;
    return version.status === 'complete' || version.checkpoint?.progressive ? version.notes : 0;
  });
  const available = $derived(hasNotes || restoringNotes > 0);
  // A manual tab choice lasts until the sidebar actually changes modes.
  let panel: string = $derived(available ? 'tracks' : 'targets');
  const manual = $derived(converter.manualTargets);
  const targeting = $derived(manual || converter.targets.length > 0);
  const instruments = $derived(converter.targets
    .filter(name => instrumentName(name).toLowerCase().includes(filter.trim().toLowerCase())));
  $effect(() => {
    converter.draft?.id;
    converter.selectedModel;
    filter = '';
  });
  $effect(() => {
    versionId;
    hasNotes;
    highlight = null;
  });
  export function showTracks() {
    if (available) panel = 'tracks';
  }
  function select(name: string, checked: boolean) {
    converter.instruments = checked ? [...converter.instruments, name] : converter.instruments.filter(id => id !== name);
  }
</script>

<div class={['sidebar-tabs', { available }]}>
  <div class="selector" inert={!available}>
    <div class="clip">
      <SlidingTabs {tabs} label={t('converter.targets')} value={panel} onselect={id => panel = id} />
    </div>
  </div>
  <div class="heading" inert={available}>
    <div class="clip"><h3>{t('converter.targets')}</h3></div>
  </div>
</div>
<SidebarPanels {tabs} value={panel}>
  {#snippet children(tab)}
    {#if tab === 'tracks'}
      {#key versionId}
        <TrackReview {tracks} {restoringNotes} bind:highlight />
      {/key}
    {:else}
      <div class="controls">
        <ToggleSwitch label={t('converter.targetAuto')} checked={!manual} disabled={!targeting} position="right"
          onchange={auto => { converter.manualTargets = !auto; if (auto) converter.instruments = []; }} />
        {#if manual}
          <SearchBox expandable={false} bind:value={filter} placeholder={t('converter.search')} />
        {/if}
      </div>
      {#if manual}
        <CustomScrollViewer padding="4px 16px 14px" gap="12px">
          {#each instruments as id (id)}
            <Checkbox checked={converter.instruments.includes(id)} label={instrumentName(id)}
              onchange={checked => select(id, checked)} />
          {:else}
            <small>{t('converter.none')}</small>
          {/each}
        </CustomScrollViewer>
        <div class="summary">
          <small>{converter.instruments.length || t('converter.chooseTarget')}</small>
          <Button variant="ghost" size="sm" disabled={!converter.instruments.length}
            onclick={() => converter.instruments = []}>{t('converter.reset')}</Button>
        </div>
      {:else}
        <div class="hint">
          <p>{t(converter.awaitingWorker ? 'converter.downloadTargets' : 'converter.targetHint')}</p>
          <Button variant="ghost" size="sm" icon="List" disabled={!targeting}
            onclick={() => converter.manualTargets = true}>{t('converter.manual')}</Button>
        </div>
      {/if}
    {/if}
  {/snippet}
</SidebarPanels>

<style>
  .sidebar-tabs { flex-shrink: 0; }
  .selector, .heading {
    display: grid;
    grid-template-rows: 0fr;
    overflow: hidden;
    opacity: 0;
    transition: grid-template-rows var(--transition-slow), opacity var(--transition-slow),
      mask-position var(--transition-slow);
  }
  .available .selector, .sidebar-tabs:not(.available) .heading {
    grid-template-rows: 1fr;
    opacity: 1;
  }
  .clip { min-height: 0; }
  .heading { mask-image: linear-gradient(to top, transparent, #000 14px); }
  .selector {
    align-content: end;
    mask-image: linear-gradient(to bottom, transparent, #000 14px);
    mask-size: 100% 200%;
  }
  .available .selector { mask-position: 0 100%; }
  .selector .clip {
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
  }
  @media (prefers-reduced-motion: reduce) {
    .selector, .heading { transition: none; }
  }
  h3 { font-size: 14px; font-weight: 600; padding: 14px 16px; margin: 0; }
  .controls { display: grid; gap: 12px; padding: 10px 16px; }
  .hint { margin: 4px 16px 0; }
  p, small { color: var(--text-secondary); font-size: 12px; line-height: 1.5; }
  p { margin: 0 0 8px; }
  .summary { display: flex; justify-content: space-between; align-items: center; padding: 8px 16px; }
</style>
