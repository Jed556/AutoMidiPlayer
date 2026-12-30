<script lang="ts">
  import type { Snippet } from 'svelte';
  import { DEFAULT_UI_PREFERENCES } from '$shared/defaults/settings';
  import type { RollTrack } from '../../utils/noteIndex';
  import type { RollSource } from './rollSource';
  import { KEY_WIDTH } from './rollLayout';
  import { layoutMarkers } from './markerLayout';
  import PianoRollCanvas from './PianoRollCanvas.svelte';
  import TimelineScrubber from './TimelineScrubber.svelte';

  interface Props {
    source: RollSource;
    active: boolean;
    renderTracks: RollTrack[];
    persistenceKey?: string;
    highlightedTrackIndex?: number | null;
    animateNotes?: boolean;
    width?: number;
    zoomX?: number;
    zoomY?: number;
    isLockedToPlayhead?: boolean;
    header?: Snippet;
    waveform?: Snippet<[{ scrollX: number; zoomX: number; playheadX: number }]>;
    empty?: Snippet;
    footer?: Snippet;
  }

  let {
    source, active, renderTracks, persistenceKey, highlightedTrackIndex, animateNotes,
    width = $bindable(0),
    zoomX = $bindable(DEFAULT_UI_PREFERENCES.studio.zoomX),
    zoomY = $bindable(DEFAULT_UI_PREFERENCES.studio.zoomY),
    isLockedToPlayhead = $bindable(DEFAULT_UI_PREFERENCES.studio.isLockedToPlayhead),
    header, waveform, empty, footer,
  }: Props = $props();

  let canvas = $state<ReturnType<typeof PianoRollCanvas>>();
  let scrollX = $state(0);
  let hoverTime = $state<number | null>(null);
  let playheadX = $state(0);
  const markers = $derived(layoutMarkers(
    source.transport.activeSong?.keyMarkers,
    source.kind === 'song' ? source.transport.selectedMarkerId : null,
  ));

  export function fitKeyHeight(previous?: RollTrack[]) {
    canvas?.fitKeyHeight(previous);
  }

  function scrollTo(x: number) {
    canvas?.cancelZoomAnimations();
    scrollX = x;
  }
</script>

<div class="roll-area" bind:clientWidth={width} style:--piano-key-width={KEY_WIDTH + 'px'}>
  {@render header?.()}
  {#if empty}
    {@render empty()}
  {:else}
    {#if waveform}
      {@render waveform({ scrollX, zoomX, playheadX })}
    {/if}
    <!-- A new recording owns a fresh tile cache. Studio keeps its canvas across song changes. -->
    {#key source.kind === 'preview' ? persistenceKey : undefined}
      <PianoRollCanvas bind:this={canvas} {source} {markers} {active} {renderTracks} {persistenceKey}
        {highlightedTrackIndex} bind:zoomX bind:zoomY bind:scrollX bind:hoverTime bind:isLockedToPlayhead
        onPlayheadPosition={x => playheadX = x} />
      <TimelineScrubber {source} {markers} {active} {renderTracks} {animateNotes} {scrollX} {zoomX}
        viewportWidth={Math.max(source.kind === 'preview' ? 100 : 200, width - KEY_WIDTH)}
        onScroll={scrollTo} controls={canvas} bind:hoverTime bind:isLockedToPlayhead />
    {/key}
  {/if}
  {@render footer?.()}
</div>

<style>
  .roll-area {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
    min-height: 0;
    height: 100%;
    position: relative;
    overflow: hidden;
    background: var(--surface-color, #121212);
    border-radius: var(--radius-md, 8px);
    container: piano-roll / inline-size;
  }
</style>
