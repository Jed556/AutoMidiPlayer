<script module lang="ts">
  type RevealJob = { measure: () => void; play: () => void };
  const pendingReveals = new Set<RevealJob>();
  let revealFlushScheduled = false;

  function scheduleReveal(job: RevealJob): () => void {
    pendingReveals.add(job);
    if (!revealFlushScheduled) {
      revealFlushScheduled = true;
      queueMicrotask(() => {
        revealFlushScheduled = false;
        const jobs = Array.from(pendingReveals);
        pendingReveals.clear();
        for (const item of jobs) item.measure();
        for (const item of jobs) item.play();
      });
    }
    return () => pendingReveals.delete(job);
  }
</script>

<script lang="ts">
  import type { Snippet } from 'svelte';
  import { animationStore } from '../../state/animationStore.svelte';
  import { playDiscoveryReveal, type DetailLayout, type RevealShape } from '../../utils/discoveryReveal';
  import DiscoveryCardSkeleton from './DiscoveryCardSkeleton.svelte';

  let { pending, index = 0, details = false, children }: {
    pending: boolean; index?: number; details?: boolean; children: Snippet;
  } = $props();
  let host: HTMLDivElement;
  let skeleton = $state<HTMLDivElement>();
  let content = $state<HTMLDivElement>();
  let showing = $state(false);
  let skeletonIndex = $state(0);

  $effect.pre(() => {
    if (!pending) return;
    // The next source may move this song to a different row mid-fade.
    // Keep the bar widths from the placeholder the user actually saw.
    skeletonIndex = index;
    showing = true;
  });
  $effect(() => {
    if (pending || !skeleton || !content) return;
    const beat = animationStore.durationMs;
    if (!beat || window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
      showing = false;
      return;
    }
    const skelEl = skeleton;
    const contentEl = content;
    const isDetails = details;
    let layout: DetailLayout | undefined;
    const shapePairs: RevealShape[] = [];
    let stop: (() => void) | undefined;
    let cancelled = false;

    const cancelPending = scheduleReveal({
      measure: () => {
        if (cancelled) return;
        if (isDetails) {
          layout = { host, content: contentEl, startHeight: skelEl.offsetHeight, endHeight: contentEl.offsetHeight };
        }
        const targets = Array.from(contentEl.querySelectorAll<HTMLElement>('[data-shape]'));
        for (const bar of skelEl.querySelectorAll<HTMLElement | SVGElement>('[data-shape]')) {
          const i = targets.findIndex((target) => target.dataset.shape === bar.dataset.shape);
          if (i < 0) continue;
          const target = targets.splice(i, 1)[0];
          shapePairs.push({ bar, target, from: bar.getBoundingClientRect(), to: target.getBoundingClientRect() });
        }
      },
      play: () => {
        if (cancelled) return;
        stop = playDiscoveryReveal(skelEl, shapePairs, beat, () => { showing = false; }, layout);
      },
    });

    return () => {
      cancelled = true;
      cancelPending();
      stop?.();
    };
  });
</script>

<div class={['slot', { revealing: showing && !pending }]} bind:this={host}>
  {#if !pending}
    <div class="content" bind:this={content} inert={showing}>{@render children()}</div>
  {/if}
  {#if pending || showing}
    <div class={['skeleton', { card: !details }]} bind:this={skeleton} aria-hidden="true">
      {#if details}
        {#each [0, 1, 2] as _}
          <div class="pair"><i data-shape="label"></i><i data-shape="value"></i></div>
        {/each}
      {:else}
        <DiscoveryCardSkeleton index={skeletonIndex} />
      {/if}
    </div>
  {/if}
</div>

<style>
  .slot { position: relative; min-width: 0; }
  .revealing { overflow: clip; border-radius: var(--radius-lg); }
  /* Keep the song controls behind the fading skeleton, even with their own z-index. */
  .revealing > .content { isolation: isolate; }
  .revealing > .skeleton { position: absolute; inset: 0 0 auto; pointer-events: none; }
  .skeleton { display: flex; flex-direction: column; gap: 0; box-sizing: border-box; }
  .card {
    height: var(--discovery-card-height); border-radius: var(--radius-lg); box-shadow: var(--card-shadow);
  }
  .pair { display: flex; justify-content: space-between; align-items: center; gap: 12px; padding: 6px 0; }
  i {
    display: block; height: 12px; overflow: hidden; position: relative; transform-origin: top left;
    border-radius: var(--radius-sm); background: color-mix(in srgb, var(--text-primary) 9%, transparent);
  }
  i::after {
    content: ''; position: absolute; inset: 0;
    background: linear-gradient(100deg, transparent, color-mix(in srgb, var(--text-primary) 12%, transparent), transparent);
    animation: shimmer 1.45s ease-in-out infinite;
  }
  [data-shape="label"] { width: 23%; height: 18px; }
  [data-shape="value"] { width: 34%; height: 18px; }
  @keyframes shimmer { from { transform: translateX(-100%); } to { transform: translateX(100%); } }
  :global(.no-animations) i::after { animation: none; opacity: 0; }
  @media (prefers-reduced-motion: reduce) { i::after { animation: none; opacity: 0; } }
</style>
