<script lang="ts">
  import { untrack, type Snippet } from 'svelte';
  import { on } from 'svelte/events';
  import { cubicInOut } from 'svelte/easing';
  import { Tween, prefersReducedMotion } from 'svelte/motion';
  import { animationStore } from '../../state/animationStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import { createFrameResizeObserver } from '../../utils/frameResizeObserver';
  import { trackAnchor, trackOffsets, trackScrollTop, trackWindow, type TrackRow } from '../../utils/trackList';
  import type CustomScrollViewer from '../Common/CustomScrollViewer.svelte';

  let {
    viewer, rows, step, panelHeight = 0, expansion = [], children,
  }: {
    viewer?: ReturnType<typeof CustomScrollViewer>;
    rows: readonly TrackRow[];
    step: number;
    panelHeight?: number;
    expansion?: readonly number[];
    children: Snippet<[index: number, first: boolean]>;
  } = $props();

  // A newly opened view starts at the shared setting. Only changes made
  // while the list is mounted should animate.
  const reveal = new Tween(Number(uiStore.showEmptyTracks), { easing: cubicInOut });
  $effect.pre(() => {
    const target = Number(uiStore.showEmptyTracks);
    const duration = prefersReducedMotion.current ? 0 : animationStore.durationMs;
    if (target !== reveal.target || !duration) void reveal.set(target, { duration });
  });

  const host = $derived(viewer?.getScrollElement());
  let viewportHeight = $state(600);
  let anchor = $state.raw({ index: 0, inset: 0 });
  const offsets = $derived(trackOffsets(rows, step, panelHeight, expansion, reveal.current));
  const scrollTop = $derived(trackScrollTop(offsets, anchor));
  const mounted = $derived(trackWindow(offsets, scrollTop, viewportHeight, step * 4));

  $effect(() => {
    const el = host;
    if (!el) return;
    const measure = () => { viewportHeight = el.clientHeight; };
    measure();
    const observer = createFrameResizeObserver(measure);
    observer.observe(el);
    const off = on(el, 'scroll', () => {
      const top = el.scrollTop;
      if (top > 0 && Math.abs(top - scrollTop) <= 0.5) return;
      anchor = trackAnchor(offsets, top);
    });
    return () => { off(); observer.disconnect(); };
  });

  // Keep the same track at the viewport edge when rows above change size.
  $effect(() => {
    const el = host;
    const list = viewer;
    offsets;
    if (!el || !list) return;
    untrack(() => {
      if (Math.abs(el.scrollTop - scrollTop) > 0.5) el.scrollTop = scrollTop;
      list.updateScrollFade();
    });
  });
</script>

<div class="track-list" style:height={`${offsets[rows.length]}px`}>
  {#each mounted as i (rows[i].track.index)}
    {const height = $derived(offsets[i + 1] - offsets[i])}
    {const full = $derived(step + panelHeight * (expansion[i] ?? 0))}
    {const sliding = $derived(rows[i].empty && reveal.current < 1)}
    <div
      class={['track-slot', { sliding }]}
      inert={rows[i].empty && !uiStore.showEmptyTracks}
      style:top={`${offsets[i]}px`}
      style:height={`${height}px`}
      style:--reveal={sliding ? Math.min(height / full, reveal.current) : undefined}
    >
      {@render children(i, i === mounted[0])}
    </div>
  {/each}
</div>

<style>
  .track-list {
    position: relative;
    flex: none;
    overflow-anchor: none;
  }

  .track-slot {
    position: absolute;
    width: 100%;
  }

  .track-slot.sliding {
    overflow: clip;
    opacity: var(--reveal);
    mask-image: linear-gradient(to bottom, black calc(100% - 28px), rgba(0, 0, 0, var(--reveal)) 100%);
  }

  .sliding > :global(.track-item) {
    transform: translateY(calc((var(--reveal) - 1) * 16px));
  }
</style>
