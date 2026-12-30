<script module lang="ts">
  import type { IconMetadata } from './iconData';
  export const metadata: IconMetadata = {
    name: 'Next',
    description: 'The triangle pulls back, pushes the bar and springs back into place.',
    params: []
  };
</script>

<script lang="ts">
  import { onDestroy } from 'svelte';
  import { prefersReducedMotion } from 'svelte/motion';
  import { fromAction } from 'svelte/attachments';
  import { animationStore } from '../../state/animationStore.svelte';
  import { iconButton } from './iconButton';

  interface Props {
    previous?: boolean;
    size?: number;
    class?: string;
    style?: string;
    title?: string;
    duration?: number;
    trigger?: number | boolean;
  }
  let {
    previous = false, size = 14, class: className = '', style = '', title, duration, trigger
  }: Props = $props();
  let triangle: SVGPathElement;
  let bar: SVGRectElement;
  const reduced = $derived(animationStore.isOff || prefersReducedMotion.current);
  let animations: Animation[] = [];

  function stop() {
    for (const animation of animations) animation.cancel();
    animations = [];
  }

  function skip() {
    const ms = (duration ?? animationStore.timing * 2.2) * 1000;
    if (reduced || ms <= 0) return;
    // Restart rapid skips from the current pose. The bar waits for contact.
    const start = getComputedStyle(triangle).transform;
    const barStart = getComputedStyle(bar).transform;
    stop();
    animations = [
      triangle.animate([
        { transform: start, easing: 'ease-out' },
        { offset: 0.28, transform: 'translateX(-2.5px) scale(0.9, 1.04)', easing: 'ease-in' },
        { offset: 0.44, transform: 'translateX(-1px)', easing: 'ease-out' },
        { offset: 0.60, transform: 'translateX(2px) scale(0.94, 1.04)', easing: 'ease-in-out' },
        { offset: 0.84, transform: 'translateX(-0.35px)', easing: 'ease-out' },
        { transform: 'none' }
      ], ms),
      bar.animate([
        { transform: barStart, easing: 'ease-out' },
        { offset: 0.24, transform: 'none' },
        { offset: 0.44, transform: 'none', easing: 'ease-out' },
        { offset: 0.60, transform: 'translateX(1.8px) scaleY(1.06)', easing: 'ease-in-out' },
        { offset: 0.84, transform: 'translateX(-0.25px)', easing: 'ease-out' },
        { transform: 'none' }
      ], ms)
    ];
  }
  $effect(() => { if (reduced) stop(); });
  onDestroy(stop);
</script>

<svg
  xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width={size} height={size}
  class="fluent-system-icon {className}" {style} fill="currentColor"
  {@attach fromAction(iconButton, () => ({ click: skip, trigger }))}
  role="img" aria-hidden={title ? undefined : 'true'}
>
  {#if title}<title>{title}</title>{/if}
  <g transform={previous ? 'translate(16 0) scale(-1 1)' : undefined}>
    <path bind:this={triangle} d="M1 1.713a.7.7 0 0 1 1.05-.606L12.94 7.394a.7.7 0 0 1 0 1.212L2.05 14.894A.7.7 0 0 1 1 14.287Z" />
    <rect bind:this={bar} x="12" y="1" width="3" height="14" rx=".7" />
  </g>
</svg>

<style>
  .fluent-system-icon {
    display: inline-block;
    vertical-align: middle;
    flex-shrink: 0;
    overflow: visible;
    pointer-events: none;
  }
  path { transform-origin: 1px 8px; }
  rect { transform-origin: 13.5px 8px; }
</style>
