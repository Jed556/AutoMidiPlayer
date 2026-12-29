<script module lang="ts">
  import type { IconMetadata } from './iconData';
  import { solveCubicBezier } from '../../utils/transitions';

  const nativeMorph = typeof CSS !== 'undefined' && CSS.supports('d', 'path("M0 0Z")');
  const easeLeft = solveCubicBezier(0.4, 0, 0.2, 1);
  const easePlay = solveCubicBezier(0.2, 0, 0, 1);
  const easePause = solveCubicBezier(0.25, 1, 0.5, 1);

  export const metadata: IconMetadata = {
    name: 'PlayPause',
    description: 'Smooth cubic-bezier morph between Play triangle and Pause bars',
    animationParamId: 'playbackStore',
    params: [
      {
        type: 'option',
        id: 'playbackStore',
        label: 'Playback State',
        defaultValue: 'play',
        options: [
          { label: 'Play', value: 'play', props: { iconName: 'Play', playing: false } },
          { label: 'Pause', value: 'pause', props: { iconName: 'Pause', playing: true } }
        ]
      }
    ]
  };
</script>

<script lang="ts">
  import { untrack } from 'svelte';
  import { prefersReducedMotion, Tween } from 'svelte/motion';
  import { animationStore } from '../../state/animationStore.svelte';
  import { leftPath, rightPath } from './playPauseMotion';

  interface Props {
    playing?: boolean;
    size?: number;
    class?: string;
    style?: string;
    title?: string;
    duration?: number;
    trigger?: number | boolean;
  }

  let {
    playing = false,
    size = 18,
    class: customClass = '',
    style = '',
    title,
    duration,
    trigger
  }: Props = $props();

  const target = $derived(Number(playing));
  const reduced = $derived(animationStore.isOff || prefersReducedMotion.current || (duration ?? 1) <= 0);
  const leftSeconds = $derived(reduced ? 0 : duration === undefined ? 0.30 : duration * 0.85);
  const rightSeconds = $derived(reduced ? 0 : duration ?? (playing ? 0.38 : 0.44));

  // WebKit draws SVG d attributes but cannot transition them with CSS.
  // Start at the actual state, including when a playing row is mounted again.
  const fallback = nativeMorph ? null : untrack(() => ({
    left: new Tween(target),
    right: new Tween(target)
  }));
  $effect(() => {
    if (!fallback || (!reduced && fallback.left.target === target)) return;
    void fallback.left.set(target, { duration: leftSeconds * 1000, easing: easeLeft });
    void fallback.right.set(target, { duration: rightSeconds * 1000, easing: playing ? easePause : easePlay });
  });
</script>

<span
  class="play-pause-icon {customClass}"
  class:playing
  style="--icon-size: {size}px; {style}"
  style:--morph-duration-left="{leftSeconds}s"
  style:--morph-duration-right="{rightSeconds}s"
  role="img"
  aria-hidden={title ? undefined : 'true'}
  {title}
>
  <svg viewBox="0 0 16 16" aria-hidden="true" focusable="false">
    <path class="shape shape-left" d={leftPath(fallback?.left.current ?? target)} />
    <path class="shape shape-right" d={rightPath(fallback?.right.current ?? target)} />
  </svg>
</span>

<style>
  .play-pause-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: var(--icon-size, 18px);
    height: var(--icon-size, 18px);
    position: relative;
    color: currentColor;
    flex-shrink: 0;
    vertical-align: middle;
    user-select: none;
    overflow: visible;
  }

  .play-pause-icon svg {
    width: 100%;
    height: 100%;
    display: block;
    overflow: visible;
  }

  .shape {
    fill: currentColor;
  }

  .shape-left {
    transition: d var(--morph-duration-left) cubic-bezier(0.4, 0, 0.2, 1);
  }

  .shape-right {
    transition: d var(--morph-duration-right) cubic-bezier(0.2, 0, 0, 1);
  }

  .playing .shape-right {
    transition-timing-function: cubic-bezier(0.25, 1, 0.5, 1);
  }
</style>
