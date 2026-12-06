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

  let { pending, index = 0, details = false, children }: {
    pending: boolean; index?: number; details?: boolean; children: Snippet;
  } = $props();
  let host: HTMLDivElement;
  let skeleton = $state<HTMLDivElement>();
  let content = $state<HTMLDivElement>();
  let showing = $state(false);

  $effect.pre(() => { if (pending) showing = true; });
  $effect(() => {
    if (pending || !skeleton || !content) return;
    const beat = animationStore.durationMs;
    if (!beat || window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
      showing = false;
      return;
    }
    const skelEl = skeleton;
    const contentEl = content;
    const easing = 'cubic-bezier(.22, 1, .36, 1)';
    const animations: Animation[] = [];
    let startHeight = 0;
    let endHeight = 0;
    const shapePairs: Array<{ bar: HTMLElement; from: DOMRect; to: DOMRect }> = [];
    let reveal: Animation | undefined;
    let cancelled = false;

    const cancelPending = scheduleReveal({
      measure: () => {
        if (cancelled) return;
        startHeight = skelEl.offsetHeight;
        endHeight = contentEl.offsetHeight;
        const targets = Array.from(contentEl.querySelectorAll<HTMLElement>('[data-shape]'));
        for (const bar of skelEl.querySelectorAll<HTMLElement>('[data-shape]')) {
          const i = targets.findIndex((target) => target.dataset.shape === bar.dataset.shape);
          if (i < 0) continue;
          shapePairs.push({
            bar,
            from: bar.getBoundingClientRect(),
            to: targets.splice(i, 1)[0].getBoundingClientRect(),
          });
        }
      },
      play: () => {
        if (cancelled) return;
        for (const { bar, from, to } of shapePairs) {
          if (from.width <= 0 || from.height <= 0) continue;
          const dy = (to.y + to.height / 2) - (from.y + from.height / 2);
          animations.push(bar.animate([
            { transform: 'none' },
            { transform: `translate(${to.x - from.x}px, ${dy}px) scaleX(${to.width / from.width})` },
          ], { duration: beat, easing, fill: 'forwards' }));
        }
        if (Math.abs(endHeight - startHeight) > 0.5) {
          const heights = [{ height: startHeight + 'px' }, { height: endHeight + 'px' }];
          for (const surface of [host, skelEl]) {
            animations.push(surface.animate(heights, { duration: beat, easing, fill: 'forwards' }));
          }
        }
        const fade = { duration: beat, delay: beat, fill: 'both' as const };
        animations.push(skelEl.animate([{ opacity: 1 }, { opacity: 0 }], fade));
        reveal = contentEl.animate([{ opacity: 0 }, { opacity: 1 }], fade);
        animations.push(reveal);
        reveal.onfinish = () => { showing = false; };
      },
    });

    return () => {
      cancelled = true;
      cancelPending();
      if (reveal) reveal.onfinish = null;
      for (const animation of animations) animation.cancel();
    };
  });
</script>

<div class="slot" class:revealing={showing && !pending} bind:this={host}>
  {#if !pending}
    <div bind:this={content} inert={showing}>{@render children()}</div>
  {/if}
  {#if pending || showing}
    <div class="skeleton" class:card={!details} bind:this={skeleton} aria-hidden="true"
      style:--title-width={`${54 + (index * 13) % 30}%`} style:--credit-width={`${32 + (index * 7) % 19}%`}>
      {#if details}
        {#each [0, 1, 2] as _}
          <div class="pair"><i data-shape="label"></i><i data-shape="value"></i></div>
        {/each}
      {:else}
        <div class="skeleton-head">
          <i data-shape="artwork"></i>
          <div class="lines"><i data-shape="title"></i><i data-shape="credit"></i></div>
        </div>
        <div class="actions"><i data-shape="stat"></i><i data-shape="save"></i><i data-shape="preview"></i></div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .slot { position: relative; min-width: 0; }
  .revealing { overflow: clip; border-radius: var(--radius-lg); }
  .revealing > .skeleton { position: absolute; inset: 0 0 auto; pointer-events: none; }
  .skeleton { display: flex; flex-direction: column; gap: 0; box-sizing: border-box; }
  .card {
    height: var(--discovery-card-height); justify-content: space-between;
    padding: 13px 15px; border: 1px solid var(--card-stroke); border-radius: var(--radius-lg);
    background: var(--card-bg); box-shadow: var(--card-shadow);
  }
  .actions { margin-top: auto; display: flex; justify-content: space-between; align-items: center; gap: 4px; }
  .pair { display: flex; justify-content: space-between; align-items: center; gap: 12px; padding: 6px 0; }
  .skeleton-head { display: flex; align-items: center; gap: 11px; }
  .lines { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  [data-shape="artwork"] { width: 44px; height: 44px; flex: none; border-radius: 6px; }

  .actions [data-shape="stat"] { margin-right: auto; }
  i {
    display: block; height: 12px; overflow: hidden; position: relative; transform-origin: top left;
    border-radius: var(--radius-sm); background: color-mix(in srgb, var(--text-primary) 9%, transparent);
  }
  i::after {
    content: ''; position: absolute; inset: 0;
    background: linear-gradient(100deg, transparent, color-mix(in srgb, var(--text-primary) 12%, transparent), transparent);
    animation: shimmer 1.45s ease-in-out infinite;
  }
  [data-shape="title"] { width: var(--title-width); height: 21px; }
  [data-shape="credit"] { width: var(--credit-width); height: 17px; }
  [data-shape="preview"], [data-shape="save"] { width: 32px; height: 32px; border-radius: 50%; }
  [data-shape="stat"] { width: 23%; height: 16px; }
  [data-shape="label"] { width: 23%; height: 18px; }
  [data-shape="value"] { width: 34%; height: 18px; }
  @keyframes shimmer { from { transform: translateX(-100%); } to { transform: translateX(100%); } }
  :global(.no-animations) i::after { animation: none; opacity: 0; }
  @media (prefers-reduced-motion: reduce) { i::after { animation: none; opacity: 0; } }
</style>
