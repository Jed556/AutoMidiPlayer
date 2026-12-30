<script module lang="ts">
  import type { IconMetadata } from './iconData';
  export const metadata: IconMetadata = {
    name: 'Delete',
    description: 'Hover to lift the lid. Click to toss a ball of paper into the bin.',
    params: [{ type: 'toggle', id: 'hovered', label: 'Open lid', defaultValue: false }]
  };
</script>

<script lang="ts">
  import { onDestroy } from 'svelte';
  import { prefersReducedMotion } from 'svelte/motion';
  import { fromAction } from 'svelte/attachments';
  import { animationStore } from '../../state/animationStore.svelte';
  import { iconButton } from './iconButton';
  import { paperFlight } from './deleteMotion';

  interface Props {
    filled?: boolean;
    hovered?: boolean;
    trigger?: number | boolean;
    size?: number;
    class?: string;
    style?: string;
    title?: string;
    duration?: number;
  }

  let {
    filled = false, hovered, trigger, size = 16, class: className = '',
    style = '', title, duration
  }: Props = $props();
  const id = $props.id();
  const reduced = $derived(animationStore.isOff || prefersReducedMotion.current);
  let inside = $state(false);
  let closed = $state(false);
  const active = $derived(hovered ?? inside);
  let lid: SVGGElement;
  let paper: SVGPathElement;
  let body: SVGGElement;
  let animations: Animation[] = [];
  let finishAt = 0;

  function stop() {
    for (const animation of animations) animation.cancel();
    animations = [];
    finishAt = 0;
  }

  function toss() {
    const ms = (duration ?? Math.min(0.9, animationStore.timing * 3.2)) * 1000;
    if (reduced || ms <= 0) return;
    const start = getComputedStyle(lid).transform;
    stop();
    closed = active;
    finishAt = performance.now() + ms;
    const raised = 'translate(5px, -1px) rotate(32deg)';
    animations = [
      lid.animate([
        { transform: start, easing: 'ease-out' },
        { offset: 0.19, transform: raised },
        { offset: 0.59, transform: raised, easing: 'ease-in' },
        { offset: 0.81, transform: 'translateY(0.7px)', easing: 'ease-out' },
        { offset: 0.90, transform: 'translateY(-0.55px) rotate(2deg)' },
        { transform: 'none' }
      ], ms),
      // End the flight behind the rim. An implicit final keyframe would
      // interpolate back to the starting position as the lid closes.
      paper.animate(paperFlight, { delay: ms * 0.08, duration: ms * 0.55 }),
      body.animate([
        { offset: 0.56, transform: 'none' },
        { offset: 0.66, transform: 'scale(1.05, 0.93)' },
        { offset: 0.8, transform: 'none' }
      ], ms)
    ];
  }

  // Keep the glyph alive when clearing a path removes its button immediately.
  function finishToss(node: SVGSVGElement) {
    const remaining = Math.max(0, finishAt - performance.now());
    const button = node.closest('button');
    if (!button || !remaining) return { duration: 0 };
    return {
      duration: remaining,
      tick(progress: number) {
        if (button.inert !== (progress < 1)) button.inert = progress < 1;
      }
    };
  }

  $effect(() => {
    if (!active) closed = false;
    if (reduced) stop();
  });
  onDestroy(stop);
</script>

<svg
  xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width={size} height={size}
  class="fluent-system-icon {className}" {style}
  {@attach fromAction(iconButton, () => ({ hover: value => inside = value, click: toss, trigger }))}
  out:finishToss|global
  role="img" aria-hidden={title ? undefined : 'true'} fill="currentColor"
>
  {#if title}<title>{title}</title>{/if}
  <defs>
    <clipPath id="{id}-mouth"><rect x="-8" y="-14" width="40" height="21" /></clipPath>
  </defs>
  <g clip-path="url(#{id}-mouth)">
    <path bind:this={paper} opacity="0" fill-rule="evenodd"
      d="M-3.6 -.6 -2.3 -3 0 -3.6 2.7 -2.5 3.6 -.2 2.6 2.4 .4 3.6 -2.4 2.7 -3.5 1Z
         M-2.4 -.7 -.4 -2.4 -.9 -.4Z M.1 -.2 2.3 .3 .3 2.1Z" />
  </g>
  <g bind:this={body} class="bin">
    {#if filled}
      <path fill-rule="evenodd" d="M4 7.5H20L19.25 19A3.2 3.2 0 0 1 16 22H8A3.2 3.2 0 0 1 4.75 19Z
        M9.8 9.5a.9.9 0 0 0 0 1.8h4.4a.9.9 0 0 0 0-1.8Z" />
    {:else}
      <path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" stroke-linecap="round"
        d="M4.8 7.8H19.2L18.45 19Q18.3 21.2 16 21.2H8Q5.7 21.2 5.55 19Z M9.7 11H14.3" />
    {/if}
  </g>
  <g bind:this={lid} class={['lid', { open: active && !closed && !reduced }]}>
    {#if filled}
      <path d="M3 6a2.6 2.6 0 0 1 2.6-2.6h2.8A2.4 2.4 0 0 1 10.8 1h2.4a2.4 2.4 0 0 1 2.4 2.4h2.8A2.6 2.6 0 0 1 21 6Z" />
    {:else}
      <path d="M3.5 5h17 M8.5 5V4a2 2 0 0 1 2-2h3a2 2 0 0 1 2 2v1"
        fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" />
    {/if}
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
  .lid {
    transform-origin: 20px 6px;
    transition: transform var(--anim-duration, 0.2s) cubic-bezier(0.2, 0.8, 0.3, 1.2);
  }
  .lid.open { transform: translate(2px, -1px) rotate(19deg); }
  .bin { transform-origin: 12px 22px; }
  @media (prefers-reduced-motion: reduce) {
    .lid { transition: none; }
  }
</style>
