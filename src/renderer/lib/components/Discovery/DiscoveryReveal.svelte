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
  import type { DiscoveryDetail } from '$shared/types/onlineMidi';
  import { animationStore } from '../../state/animationStore.svelte';
  import { playDiscoveryReveal, type DetailLayout, type RevealShape } from '../../utils/discoveryReveal';
  import DiscoveryCardSkeleton from './DiscoveryCardSkeleton.svelte';
  import DiscoveryBar from './DiscoveryBar.svelte';

  let { pending, index = 0, details, children }: {
    pending: boolean; index?: number; details?: DiscoveryDetail[]; children: Snippet;
  } = $props();
  let host: HTMLDivElement;
  let skeleton = $state<HTMLDivElement>();
  let content = $state<HTMLDivElement>();
  let showing = $state(false);
  let skeletonIndex = $state(0);
  let fields = $state.raw<(DiscoveryDetail | null)[]>([]);

  $effect.pre(() => {
    if (!pending) return;
    // The next source may move this song to a different row mid-fade.
    // Keep the bar widths from the placeholder the user actually saw.
    skeletonIndex = index;
    if (details) fields = details.length ? details : [null, null, null];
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
    const isDetails = !!details;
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

<div class={['slot', { revealing: showing && !pending, details: !!details }]} bind:this={host}>
  {#if !pending}
    <div class="content" bind:this={content} inert={showing}>{@render children()}</div>
  {/if}
  {#if pending || showing}
    <div class={['skeleton', { card: !details }]} bind:this={skeleton} aria-hidden="true">
      {#if details}
        {#each fields as field}
          <div class="pair">
            <DiscoveryBar shape="label" text={field?.label} width="23%" />
            <DiscoveryBar shape="value" text={field?.value} width="34%" />
          </div>
        {/each}
      {:else}
        <DiscoveryCardSkeleton index={skeletonIndex} />
      {/if}
    </div>
  {/if}
</div>

<style>
  .slot { position: relative; min-width: 0; }
  .details { flex: none; }
  .revealing { overflow: clip; border-radius: var(--radius-lg); }
  /* Keep the song controls behind the fading skeleton, even with their own z-index. */
  .revealing > .content { isolation: isolate; }
  .revealing > .skeleton { position: absolute; inset: 0 0 auto; pointer-events: none; }
  .skeleton { display: flex; flex-direction: column; gap: 0; box-sizing: border-box; }
  .card {
    height: var(--discovery-card-height); border-radius: var(--radius-lg); box-shadow: var(--card-shadow);
  }
  .pair { flex: none; display: flex; align-items: center; gap: 12px; padding: 6px 0; font-size: 13px; line-height: 18px; }
</style>
