<script lang="ts">
  import type { Snippet } from 'svelte';
  import { cubicOut } from 'svelte/easing';
  import { animationStore } from '../../state/animationStore.svelte';
  import { randomSkeletonWidth } from './skeletonWidth';

  let { loading, width = '8ch', randomWidth = true, children }: {
    loading: boolean;
    width?: string;
    randomWidth?: boolean;
    children: Snippet;
  } = $props();

  // Read both widths after Svelte has populated the text. Only the outgoing
  // bar scales, so the text keeps its metrics and no resize observer is needed.
  function reveal(bar: HTMLElement) {
    return () => {
      const duration = animationStore.durationMs;
      if (!duration || window.matchMedia('(prefers-reduced-motion: reduce)').matches ||
          document.documentElement.classList.contains('no-animations')) return { duration: 0 };
      const from = bar.getBoundingClientRect().width;
      const to = bar.previousElementSibling?.getBoundingClientRect().width;
      if (!from || !to) return { duration: 0 };
      const delta = to / from - 1;
      return {
        duration,
        css: (t: number, u: number) => `opacity: ${t}; transform: scaleX(${1 + delta * cubicOut(u)})`,
      };
    };
  }
</script>

<span class="skeleton-text" aria-busy={loading || undefined}>
  <span class={['value', { loading }]} aria-hidden={loading || undefined}>{@render children()}</span>
  {#if loading}
    {const fraction = randomSkeletonWidth()}
    <span class="bar" aria-hidden="true" style:width style:scale={randomWidth ? `${fraction} 1` : undefined} out:reveal></span>
  {/if}
</span>

<style>
  .skeleton-text {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    align-items: center;
    min-width: 0;
    max-width: 100%;
    text-overflow: inherit;
  }
  .value, .bar { grid-area: 1 / 1; max-width: 100%; }
  .value {
    width: fit-content;
    overflow: hidden;
    text-overflow: inherit;
    transition: opacity var(--transition-normal);
  }
  .value.loading { visibility: hidden; opacity: 0; transition: none; }
  .bar {
    height: 1lh;
    border-radius: .3em;
    background: color-mix(in srgb, var(--text-primary) 10%, transparent);
    transform-origin: left center;
    pointer-events: none;
    overflow: hidden;
  }
  .bar::after {
    content: '';
    display: block;
    height: 100%;
    background: linear-gradient(100deg, transparent, color-mix(in srgb, var(--text-primary) 12%, transparent), transparent);
    animation: shimmer 1.45s ease-in-out infinite;
  }
  @keyframes shimmer { from { transform: translateX(-100%); } to { transform: translateX(100%); } }
  @media (prefers-reduced-motion: reduce) {
    .bar::after { animation: none; }
    .value { transition: none; }
  }
  :global(.no-animations) .bar::after { animation: none; }
  :global(.no-animations) .value { transition: none; }
</style>
