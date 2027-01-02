<script lang="ts">
  import { onDestroy } from 'svelte';
  import { cubicOut } from 'svelte/easing';
  import type { ConversionVersion } from '$shared/types/converter';
  import { t } from '../../i18n';
  import { animationStore } from '../../state/animationStore.svelte';
  import { converterStore as converter } from '../../state/converterStore.svelte';
  import type { RollTrack } from '../../utils/noteIndex';
  import Button from '../Common/Button.svelte';
  import CustomScrollViewer from '../Common/CustomScrollViewer.svelte';
  import TrackCard from './TrackCard.svelte';
  import { versionLabel } from './presentation';

  let { tracks, restoringNotes = 0, highlight = $bindable(null) }: {
    tracks: RollTrack[];
    restoringNotes?: number;
    highlight?: number | null;
  } = $props();

  const review = converter.review;
  const comparison = converter.comparison;
  const completed = $derived(converter.draft?.versions.filter(v => v.status === 'complete' && v.parts.length) ?? []);
  const complete = $derived(!converter.stream && converter.version?.status === 'complete');
  const canCombine = $derived(complete && completed.length > 1);
  const disabled = $derived(!complete || !tracks.length || !review.count || review.saving || converter.combining);
  const expanded = $derived(comparison.expanded);
  let viewport = $state<HTMLDivElement>();

  function toggle() {
    if (expanded) {
      converter.closeComparison();
    } else {
      viewport?.scrollTo(0, 0);
      void converter.openComparison();
    }
  }

  onDestroy(() => converter.closeComparison());

  function reveal(node: HTMLElement) {
    if (animationStore.isOff || window.matchMedia('(prefers-reduced-motion: reduce)').matches) return { duration: 0 };
    const height = node.scrollHeight;
    return {
      duration: animationStore.durationMs,
      easing: cubicOut,
      css: (t: number, u: number) => `
        height: ${height * t}px; overflow: hidden;
        transform: translateY(${-12 * u}px); opacity: ${Math.min(1, t * 1.5)};
        mask-image: linear-gradient(to bottom, #000 40%, transparent 62%);
        mask-size: 100% 260%; mask-position: 0 ${u * 100}%; mask-repeat: no-repeat;
      `,
    };
  }
</script>

{#snippet heading(version: ConversionVersion)}
  <h4>{versionLabel(version, t)}</h4>
{/snippet}

<div class="review-header">
  <span aria-live="polite">{complete
    ? t('converter.saveCount', { count: expanded ? comparison.ids.length : review.count, total: expanded ? comparison.controls.length : converter.parts.length })
    : t('converter.previewCount', { count: restoringNotes || tracks.reduce((sum, track) => sum + track.notes.length, 0) })}</span>
  {#if canCombine}
    <Button variant="ghost" size="sm" icon={expanded ? 'Dismiss' : 'Merge'} disabled={!tracks.length || review.saving || converter.combining}
      ariaExpanded={expanded} title={expanded ? t('dialogs.cancel') : t('converter.combineTracks')}
      onclick={toggle}>{t(expanded ? 'dialogs.cancel' : 'converter.combine')}</Button>
  {/if}
</div>
<CustomScrollViewer padding="0 10px 8px" overlayScrollbar bind:scrollContainer={viewport}
  contentStyle="overflow-anchor: none;" ariaLabel={t('converter.detected')}>
  {#if expanded && converter.version}
    <div class="reveal" transition:reveal>{@render heading(converter.version)}</div>
  {/if}
  {#each tracks as track, i (track.index)}
    {const part = $derived(converter.parts[i])}
    {#if part && review.controls[i]}
      <TrackCard {track} {part} bind:highlight />
    {/if}
  {/each}
  {#each comparison.groups as group (group.version.id)}
    <section class="reveal" transition:reveal>
      {@render heading(completed.find(v => v.id === group.version.id) ?? group.version)}
      {#each group.tracks ?? [] as track, i (track.index)}
        <TrackCard {track} part={group.version.parts[i]} bind:highlight />
      {:else}
        <small>{t('converter.midiUnavailable')}</small>
      {/each}
    </section>
  {/each}
</CustomScrollViewer>
<div class="destinations">
  {#if expanded}
    <small>{t('converter.combineHint')}</small>
    <Button variant="ghost" colorMode="accent" icon="Merge" disabled={!comparison.canCreate || converter.combining}
      onclick={() => converter.draft && converter.combine(converter.draft.id, comparison.ids)}>
      {t('converter.createCombined', { count: comparison.ids.length })}
    </Button>
  {:else}
    <Button variant="ghost" icon="ArrowExportUp" iconSize={15} disabled={disabled}
      onclick={() => converter.save('export')}>{t('converter.exportMidi')}</Button>
    <Button variant="ghost" colorMode="accent" icon="Add" iconSize={15} disabled={disabled}
      onclick={() => converter.save('songs')}>{t('converter.addSongs')}</Button>
  {/if}
</div>

<style>
  .review-header, .destinations { display: flex; align-items: center; justify-content: space-between; flex-shrink: 0; }
  .review-header { margin: 4px 12px 4px 16px; min-height: 30px; font-size: 12px; color: var(--text-secondary); }
  .reveal { flex: none; }
  h4 { margin: 0; padding: 3px 6px 7px; font-size: 12.5px; font-weight: 600; overflow-wrap: anywhere; }
  section h4 { padding-top: 10px; }
  small { display: block; color: var(--text-secondary); font-size: 11.5px; line-height: 1.35; padding: 0 6px; }
  .destinations { padding: 6px 8px; }
</style>
